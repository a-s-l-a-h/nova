# =========================================================================
  # 💡 WHY THE PREVIOUS IPC (SOCKET) CONNECTION WAS FAILING AND HOW IT WAS FIXED
  # =========================================================================
  # If you ever modify the IPC (Unix Socket) or OS Process management in the
  # future, keep these three strict Erlang/Elixir rules in mind. These were the
  # reasons the `chat.py` client was hanging at "Connecting to supervisor...":
  #
  # 1. UNIX SOCKET PERMISSIONS (The `File.chmod!` fix)
  #    - By default, Erlang creates Unix domain sockets using the OS's strict
  #      `umask` (often 0600 or 0755).
  #    - This caused external binaries (like the Rust manager or Python client)
  #      to be silently denied OS-level permission to connect to the socket.
  #    - FIX: We now explicitly call `File.chmod!(state.socket_path, 0o777)`
  #      right after `:gen_tcp.listen` to guarantee read/write access.
  #
  # 2. SOCKET OWNERSHIP TRANSFER (The `:gen_tcp.controlling_process` fix)
  #    - In the BEAM (Erlang VM), the process that calls `:gen_tcp.accept`
  #      becomes the exclusive "owner" of that socket.
  #    - If you spawn a *new* background process to handle the `recv` loop
  #      (which we do so the acceptor isn't blocked), that new process is
  #      NOT allowed to receive data. The socket will just hang or close.
  #    - FIX: The accepting process must explicitly hand over the keys to the
  #      new process using `:gen_tcp.controlling_process(client_sock, pid)`.
  #
  # 3. ZOMBIE OS PROCESSES (The `kill_stale_manager` fix)
  #    - If Elixir crashes or is stopped via Ctrl+C, the OS process running
  #      `nova_bus_manager` might stay alive in the background (a zombie).
  #    - When Elixir restarts, it creates a new GenServer, but the zombie manager
  #      is still holding the IPC socket hostage. The Python client connects to
  #      the zombie, which can no longer talk to the Elixir GUI.
  #    - FIX: We now read the `/tmp/novabus_test.pid` file on boot and use an
  #      OS-level `kill -15 <pid>` to strictly terminate old rust managers.
  # =========================================================================

  # --- INLINE EXAMPLES FOR FUTURE REFERENCE ---

  # 1. Where the permissions are fixed:
  # defp start_unix_socket(state) do
  #   ...
  #   case :gen_tcp.listen(0, [{:ifaddr, {:local, state.socket_path}} | opts]) do
  #     {:ok, sock} ->
  #       # REQUIRED: Override Erlang's strict umask so external clients can connect
  #       File.chmod!(state.socket_path, 0o777)
  #       {:ok, sock}
  #   ...
  # end

  # 2. Where the ownership is transferred:
  # defp accept_loop(parent, listen_sock) do
  #   case :gen_tcp.accept(listen_sock) do
  #     {:ok, client_sock} ->
  #       # 1. Spawn the worker
  #       pid = spawn(fn -> handle_client_socket(parent, client_sock) end)
  #       # 2. REQUIRED: Give the socket to the newly spawned worker process!
  #       :gen_tcp.controlling_process(client_sock, pid)
  #       accept_loop(parent, listen_sock)
  #   ...
  # end

  # 3. Where the Zombie killing happens:
  # defp kill_stale_manager(state) do
  #   ...
  #   # REQUIRED: Erlang's Port/Exec doesn't always kill children on crash.
  #   # We manually send a SIGTERM to the OS process ID saved in the pid file.
  #   System.cmd("kill", ["-15", to_string(os_pid)], stderr_to_stdout: true)
  #   ...
  # end


defmodule NovaSupervisor.BusManager do
  use GenServer
  require Logger

  alias NovaSupervisor.ProjectSchema

  @sock_dir "/tmp"

  defstruct [
    :project, :erl_pid, :socket_path, :pid_path,
    :listen_socket, :log_lines, :client_states, :latest_metrics
  ]

  # ── Public API ────────────────────────────────────────────────────────────

  def start_link({%ProjectSchema{} = project, via}) do
    GenServer.start_link(__MODULE__, project, name: via)
  end

  def send_command(project_name, cmd) do
    case NovaSupervisor.BusManagerSupervisor.manager_pid(project_name) do
      {:ok, pid} -> GenServer.call(pid, {:send_command, cmd})
      err -> err
    end
  end

  def get_state(project_name) do
    case NovaSupervisor.BusManagerSupervisor.manager_pid(project_name) do
      {:ok, pid} -> GenServer.call(pid, :get_state)
      _ -> nil
    end
  end

  # ── GenServer Callbacks ───────────────────────────────────────────────────

  @impl true
  def init(%ProjectSchema{} = project) do
    Process.flag(:trap_exit, true)

    sock_path = "#{@sock_dir}/novabus_ctrl_#{project.name}.sock"
    pid_path = "#{@sock_dir}/novabus_#{project.name}.pid"

    Logger.info("[DAEMON] Initializing BusManager for project: #{project.name}")

    state = %__MODULE__{
      project: project, socket_path: sock_path, pid_path: pid_path,
      log_lines: [], client_states: %{}, latest_metrics: nil,
      listen_socket: nil, erl_pid: nil
    }

    kill_stale_manager(state)

    case start_unix_socket(state) do
      {:ok, listen_sock} ->
        Logger.info("[DAEMON] Unix socket bound at #{sock_path}")
        state = %{state | listen_socket: listen_sock}

        case start_manager_binary(state) do
          {:ok, erl_pid} ->
            Logger.info("[DAEMON] Manager binary started successfully.")
            state = %{state | erl_pid: erl_pid}

            send(self(), :accept_client)
            send(self(), :sync_db_state)

            {:ok, state}

          {:error, reason} ->
            Logger.error("[DAEMON] Failed to start manager binary: #{reason}")
            {:stop, "Binary failed to start: #{reason}"}
        end

      {:error, reason} ->
        Logger.error("[DAEMON] Failed to bind Unix socket: #{inspect(reason)}")
        {:stop, "Socket bind failed: #{inspect(reason)}"}
    end
  end

  @impl true
  def handle_info(:accept_client, state) do
    # Run accept_loop asynchronously so GenServer isn't blocked
    parent = self()
    Task.start(fn -> accept_loop(parent, state.listen_socket) end)
    {:noreply, state}
  end

  def handle_info(:sync_db_state, state) do
    Process.sleep(1000)
    project = state.project

    log(state, "[DAEMON] Syncing database state to manager...")

    Enum.each(project.zones, fn {zname, zcfg} ->
      send_to_manager(state, "CREATE_ZONE #{zname} #{Jason.encode!(zcfg)}")
      Process.sleep(50)
    end)

    Enum.each(project.permissions || %{}, fn {proc, rules} ->
      Enum.each(rules, fn {zname, level} ->
        send_to_manager(state, "PERMISSION_UPDATE #{proc} #{zname} #{level}")
      end)
    end)

    log(state, "[DAEMON] Database sync complete.")
    {:noreply, state}
  end

  def handle_info({:manager_output, line}, state) do
    state = %{state | log_lines: Enum.take([line | state.log_lines], 200)}
    state = handle_manager_line(line, state)
    {:noreply, state}
  end

  def handle_info({:client_connected, name, socket}, state) do
    log(state, "[DAEMON] Client registered: #{name}")

    project = state.project
    perms = project.permissions || %{}
    p_perms = Map.get(perms, name, %{})
    d_perms = Map.get(perms, "default", %{})

    all_zones = Map.keys(p_perms) ++ Map.keys(d_perms)
    perm_lines = all_zones
      |> Enum.uniq()
      |> Enum.flat_map(fn z ->
        p = Map.get(p_perms, z, Map.get(d_perms, z))
        if p && p not in ["deny", "no_access"], do: ["PERMISSION #{z} #{p}"], else: []
      end)

    # Build response just like Python does
    msg = (perm_lines ++ ["READY"]) |> Enum.join("\n")
    :gen_tcp.send(socket, msg <> "\n")

    # Alert the Rust manager
    send_to_manager(state, "REGISTER_CLIENT #{name}")

    client_states = Map.put(state.client_states, name, %{status: "initializing", fault: nil, socket: socket})
    broadcast(state.project.name, :state_updated)
    {:noreply, %{state | client_states: client_states}}
  end

  def handle_info({:client_message, name, msg}, state) do
    state = handle_client_message(name, msg, state)
    {:noreply, state}
  end

  def handle_info({:client_disconnected, name}, state) do
    log(state, "[DAEMON] Client disconnected: #{name}")
    broadcast(state.project.name, :state_updated)
    {:noreply, %{state | client_states: Map.delete(state.client_states, name)}}
  end

  # Catch-all for linked processes exiting (e.g. erlexec port closing)
  def handle_info({:EXIT, pid_or_port, reason}, state) do
    Logger.debug("[DAEMON] Linked process/port exited: #{inspect(pid_or_port)}, Reason: #{inspect(reason)}")
    {:noreply, state}
  end

  def handle_info(_msg, state), do: {:noreply, state}

  @impl true
  def handle_call({:send_command, cmd}, _from, state) do
    send_to_manager(state, cmd)
    {:reply, :ok, state}
  end

  def handle_call(:get_state, _from, state) do
    {:reply, state, state}
  end

  @impl true
  def terminate(reason, state) do
    Logger.info("[DAEMON] Terminating BusManager. Reason: #{inspect(reason)}")

    # FIX: Broadcast SHUTDOWN to all active client sockets so they close nicely
    Enum.each(state.client_states, fn {_name, client} ->
      if client[:socket], do: :gen_tcp.send(client.socket, "SHUTDOWN\n")
    end)

    send_to_manager(state, "SHUTDOWN")
    if state.erl_pid, do: :exec.stop(state.erl_pid)
    if state.listen_socket, do: :gen_tcp.close(state.listen_socket)
    kill_stale_manager(state)
    :ok
  end

  # ── Private Helpers ───────────────────────────────────────────────────────

  defp kill_stale_manager(state) do
    if File.exists?(state.pid_path) do
      try do
        pid_str = File.read!(state.pid_path) |> String.trim()
        os_pid = String.to_integer(pid_str)
        System.cmd("kill", ["-15", to_string(os_pid)], stderr_to_stdout: true)
      rescue _ -> :ok end
    end
    File.rm(state.socket_path)
    File.rm(state.pid_path)
  end

  defp start_unix_socket(state) do
    File.rm(state.socket_path)
    opts = [:binary, packet: :line, active: false, reuseaddr: true]
    case :gen_tcp.listen(0, [{:ifaddr, {:local, state.socket_path}} | opts]) do
      {:ok, sock} ->
        # FIX: Ensure socket file permissions allow the C++ client to connect!
        File.chmod!(state.socket_path, 0o777)
        {:ok, sock}
      {:error, _} = err -> err
    end
  end

  defp start_manager_binary(state) do
    proj = state.project
    manager_bin = proj.manager_path

    candidates = [
      manager_bin,
      "./nova_bus_manager",
      "./target/release/nova_bus_manager",
      "./target/debug/nova_bus_manager",
      "../target/release/nova_bus_manager"
    ]

    found_bin = Enum.find(candidates, fn path -> path && File.exists?(path) end)

    if is_nil(found_bin) do
      {:error, "Manager binary not found. Searched paths: #{inspect(candidates)}"}
    else
      args = [
        "--nova-bus-project", proj.name,
        "--log-level", proj.log_level,
        "--log-path", proj.log_path,
        "--metrics-interval-ms", to_string(proj.metrics_interval_ms),
        "--no-config"
      ] ++ if(proj.metrics_enabled, do: ["--metrics-enabled"], else: [])

      env = [{"NOVA_BUS_PROJECT_NAME", proj.name}]
      caller = self()

      log(state, "[DAEMON] Executing: #{found_bin} #{Enum.join(args, " ")}")

      exec_opts = [
        :stdin,
        {:env, env},
        {:stdout, fn _, _, data -> send(caller, {:manager_output, String.trim(data)}) end},
        {:stderr, fn _, _, data -> send(caller, {:manager_output, "[ERR] #{String.trim(data)}"}) end}
      ]

      case :exec.run([found_bin | args], exec_opts) do
        {:ok, erl_pid, os_pid} ->
          File.write!(state.pid_path, to_string(os_pid))
          {:ok, erl_pid}
        {:error, reason} ->
          {:error, inspect(reason)}
      end
    end
  end

  defp send_to_manager(state, cmd) do
    if state.erl_pid do
      :exec.send(state.erl_pid, cmd <> "\n")
    end
  end

  # --- Socket Reception Logic ---

  defp accept_loop(parent, listen_sock) do
    case :gen_tcp.accept(listen_sock) do
      {:ok, client_sock} ->
        Logger.info("[DAEMON] OS level socket connection accepted.")

        # Spawn a dedicated process for this client
        pid = spawn(fn -> handle_client_socket(parent, client_sock) end)

        # FIX: Explicitly transfer ownership of the TCP socket to the new process
        :gen_tcp.controlling_process(client_sock, pid)

        accept_loop(parent, listen_sock)

      # 💡 FIX: When the socket is manually closed on Stop, break the loop!
      {:error, :closed} ->
        Logger.info("[DAEMON] Listen socket closed. Halting accept loop.")
        :ok

      {:error, reason} ->
        Logger.error("[DAEMON] Socket accept error: #{inspect(reason)}")
        # Prevent 100% CPU usage if another non-closed error is spamming
        Process.sleep(100)
        accept_loop(parent, listen_sock)
    end
  end

  defp handle_client_socket(parent, socket) do
    case :gen_tcp.recv(socket, 0, 5000) do
      {:ok, data} ->
        if String.starts_with?(data, "REGISTER ") do
          name = String.replace_prefix(data, "REGISTER ", "") |> String.trim()
          send(parent, {:client_connected, name, socket})
          client_recv_loop(parent, name, socket)
        else
          Logger.warning("[DAEMON] Invalid handshake string: #{inspect(data)}")
          :gen_tcp.close(socket)
        end
      {:error, reason} ->
        Logger.error("[DAEMON] Handshake timeout or error: #{inspect(reason)}")
        :gen_tcp.close(socket)
    end
  end

  defp client_recv_loop(parent, name, socket) do
    # :infinity allows the client to idle forever without timing out and disconnecting
    case :gen_tcp.recv(socket, 0, :infinity) do
      {:ok, data} ->
        # Because `packet: :line` is enabled on the socket, `data` is exactly one line.
        line = String.trim(data)
        if line != "" do
          send(parent, {:client_message, name, line})
        end
        client_recv_loop(parent, name, socket)

      {:error, reason} ->
        Logger.info("[DAEMON] Client #{name} socket closed: #{inspect(reason)}")
        send(parent, {:client_disconnected, name})
        :gen_tcp.close(socket)
    end
  end

  # --- Message Handlers ---

  defp handle_client_message(_name, "COMMAND " <> cmd, state) do
    if String.starts_with?(cmd, ["CREATE", "DESTROY", "PERMISSION_UPDATE", "GET_METRICS"]) do
      send_to_manager(state, cmd)
    end
    state
  end

  defp handle_client_message(name, "STATUS " <> status, state) do
    log(state, "[CLIENT #{name}] STATUS changed to: #{status}")
    client_states = put_in(state.client_states, [name, :status], status)
    broadcast(state.project.name, :state_updated)
    %{state | client_states: client_states}
  end

  defp handle_client_message(name, "FAULT " <> fault, state) do
    log(state, "[CLIENT #{name}] ⚠️ FAULT REPORTED: #{fault}")
    client_states = put_in(state.client_states, [name, :fault], fault)
    broadcast(state.project.name, :state_updated)
    %{state | client_states: client_states}
  end

  defp handle_client_message(_, _, state), do: state

  # --- Manager Output Handlers ---

  defp handle_manager_line("METRICS " <> json, state) do
    broadcast(state.project.name, {:metrics, json})
    %{state | latest_metrics: json}
  end

  defp handle_manager_line("PERMISSION_UPDATED " <> rest, state) do
    [proc, zone, level] = String.split(rest, " ", parts: 3)
    log(state, "[MANAGER] PERMISSION_UPDATED #{proc} #{zone} #{level}")

    # FIX: Actually send the command down the TCP socket to the running terminal!
    client = Map.get(state.client_states, proc)
    if client && client[:socket] do
      :gen_tcp.send(client.socket, "PERMISSION_UPDATE #{zone} #{level}\n")
    end

    state
  end

  defp handle_manager_line("ZONE_EXPIRED_BROADCAST " <> zone, state) do
    log(state, "[MANAGER] ZONE_EXPIRED_BROADCAST #{zone}")
    broadcast(state.project.name, {:zone_expired, zone})
    state
  end

  defp handle_manager_line(line, state) do
    log(state, "[MANAGER] #{line}")
    state
  end

  defp broadcast(project_name, msg) do
    Phoenix.PubSub.broadcast(NovaSupervisor.PubSub, "project:#{project_name}", msg)
  end

  defp log(state, line) do
    Logger.info(line)
    broadcast(state.project.name, {:log, line})
  end
end
