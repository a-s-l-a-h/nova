defmodule NovaSupervisor.ProcessWorker do
  use GenServer
  require Logger

  defstruct [:proc, :os_pid, :status, :log_lines,
             # code-server sub-process
             :cs_os_pid, :cs_status, :cs_log_lines]

  # ── Public API ────────────────────────────────────────────────────────────

  def start_link({%NovaSupervisor.ProcessSchema{} = proc, via}) do
    GenServer.start_link(__MODULE__, proc, name: via)
  end

  def get_state(project_name, proc_id) do
    case NovaSupervisor.ProcessSupervisor.worker_pid(project_name, proc_id) do
      {:ok, pid} -> GenServer.call(pid, :get_state)
      _ -> nil
    end
  end

  def stop_process(project_name, proc_id) do
    case NovaSupervisor.ProcessSupervisor.worker_pid(project_name, proc_id) do
      {:ok, pid} -> GenServer.call(pid, :stop_process)
      err -> err
    end
  end

  def start_code_server(project_name, proc_id) do
    case NovaSupervisor.ProcessSupervisor.worker_pid(project_name, proc_id) do
      {:ok, pid} -> GenServer.call(pid, :start_code_server)
      err -> err
    end
  end

  def stop_code_server(project_name, proc_id) do
    case NovaSupervisor.ProcessSupervisor.worker_pid(project_name, proc_id) do
      {:ok, pid} -> GenServer.call(pid, :stop_code_server)
      err -> err
    end
  end

  # ── GenServer Callbacks ───────────────────────────────────────────────────

  @impl true
  def init(%NovaSupervisor.ProcessSchema{} = proc) do
    Process.flag(:trap_exit, true)
    state = %__MODULE__{
      proc: proc,
      os_pid: nil,
      status: :pending,
      log_lines: [],
      cs_os_pid: nil,
      cs_status: :stopped,
      cs_log_lines: []
    }
    send(self(), :run)
    {:ok, state}
  end

  @impl true
  def handle_info(:run, state) do
    Logger.info("[WORKER] Launching process: #{state.proc.display_name}")
    case launch(state.proc) do
      {:ok, os_pid} ->
        Logger.info("[WORKER] Process launched. OS PID: #{os_pid}")
        broadcast(state.proc, {:status, :running})
        {:noreply, %{state | os_pid: os_pid, status: :running}}
      {:error, reason} ->
        Logger.error("[WORKER] Failed to launch process: #{reason}")
        append_log(state, "[ERROR] #{reason}")
        |> Map.put(:status, :error)
        |> then(&{:noreply, &1})
    end
  end

  def handle_info({:stdout, _pid, data}, state) do
    line = String.trim(data)
    state = append_log(state, line)
    broadcast(state.proc, {:log, line})
    {:noreply, state}
  end

  def handle_info({:cs_stdout, _pid, data}, state) do
    line = String.trim(data)
    lines = [line | state.cs_log_lines] |> Enum.take(100)
    broadcast(state.proc, {:cs_log, line})
    {:noreply, %{state | cs_log_lines: lines}}
  end

  def handle_info({:DOWN, os_pid, :process, _pid, status}, state) when state.os_pid == os_pid do
    Logger.info("[WORKER] Process exited. OS PID: #{os_pid}, Status: #{inspect(status)}")
    exit_status = case status do
      :normal -> :ok
      {:exit_status, 0} -> :ok
      0 -> :ok
      _ -> :error
    end
    broadcast(state.proc, {:status, exit_status})
    {:noreply, %{state | status: exit_status, os_pid: nil}}
  end

  def handle_info({:DOWN, os_pid, :process, _pid, _status}, state) when state.cs_os_pid == os_pid do
    Logger.info("[WORKER] Code-server exited. OS PID: #{os_pid}")
    broadcast(state.proc, {:cs_status, :stopped})
    {:noreply, %{state | cs_status: :stopped, cs_os_pid: nil}}
  end

  def handle_info(_, state), do: {:noreply, state}

  @impl true
  def handle_call(:get_state, _from, state), do: {:reply, state, state}

  def handle_call(:stop_process, _from, state) do
    if state.os_pid do
      Logger.info("[WORKER] Manually stopping process. OS PID: #{state.os_pid}")
      :exec.stop(state.os_pid)
    end
    {:reply, :ok, %{state | status: :stopped, os_pid: nil}}
  end

  def handle_call(:start_code_server, _from, state) do
    if state.cs_os_pid do
      {:reply, {:error, :already_running}, state}
    else
      case launch_code_server(state.proc) do
        {:ok, os_pid} ->
          Logger.info("[WORKER] Code-server started. OS PID: #{os_pid}")
          broadcast(state.proc, {:cs_status, :running})
          {:reply, :ok, %{state | cs_os_pid: os_pid, cs_status: :running}}
        {:error, reason} ->
          Logger.error("[WORKER] Code-server failed: #{reason}")
          {:reply, {:error, reason}, %{state | cs_status: :error}}
      end
    end
  end

  def handle_call(:stop_code_server, _from, state) do
    if state.cs_os_pid do
      Logger.info("[WORKER] Stopping code-server. OS PID: #{state.cs_os_pid}")
      :exec.stop(state.cs_os_pid)
    end
    broadcast(state.proc, {:cs_status, :stopped})
    {:reply, :ok, %{state | cs_status: :stopped, cs_os_pid: nil}}
  end

  @impl true
  def terminate(_reason, state) do
    if state.os_pid, do: :exec.stop(state.os_pid)
    if state.cs_os_pid, do: :exec.stop(state.cs_os_pid)
    :ok
  end

  # ── Private: main process launch ─────────────────────────────────────────

  defp launch(proc) do
    env = build_env(proc)
    caller = self()

    cmd = if proc.run_in_terminal do
      script_path = Path.join(System.tmp_dir!(), "novabus_run_#{proc.id}.#{if match?({:win32, _}, :os.type()), do: "bat", else: "sh"}")
      case :os.type() do
        {:win32, _} ->
          File.write!(script_path, "@echo off\r\nset NOVA_BUS_PROJECT_NAME=#{proc.project_name}\r\necho [NovaBus] Environment locked to Project: #{proc.project_name}\r\n#{proc.command}\r\npause")
          "cmd /c start cmd /c \"#{script_path}\""
        {:unix, :darwin} ->
          File.write!(script_path, "#!/bin/bash\nexport NOVA_BUS_PROJECT_NAME=#{proc.project_name}\necho \"[NovaBus] Environment locked to Project: #{proc.project_name}\"\n#{proc.command}\nexec bash")
          File.chmod!(script_path, 0o755)
          "open \"#{script_path}\""
        {:unix, _} ->
          File.write!(script_path, "#!/bin/bash\nexport NOVA_BUS_PROJECT_NAME=#{proc.project_name}\necho \"[NovaBus] Environment locked to Project: #{proc.project_name}\"\n#{proc.command}\nexec bash")
          File.chmod!(script_path, 0o755)
          "gnome-terminal -- \"#{script_path}\" || xterm -hold -e \"#{script_path}\""
      end
    else
      # 💡 FIX: Explicitly run in bash so commands like `source` work properly
      case :os.type() do
        {:win32, _} -> "cmd /c #{proc.command}"
        _ -> ["/bin/bash", "-c", proc.command]
      end
    end

    exec_opts = [
      :monitor, # 💡 FIX: Use :monitor instead of the invalid :down option
      {:env, env},
      {:stdout, fn _, _, data -> send(caller, {:stdout, self(), data}) end},
      {:stderr, fn _, _, data -> send(caller, {:stdout, self(), "[ERR] #{data}"}) end}
    ]

    case :exec.run(cmd, exec_opts) do
      {:ok, _, os_pid} -> {:ok, os_pid}
      {:error, reason} -> {:error, inspect(reason)}
    end
  end

  # ── Private: code-server launch ───────────────────────────────────────────
  # Exports ALL env vars (project name + user-defined) so the developer
  # opening code-server in the browser already has the full environment.

  defp launch_code_server(proc) do
  caller = self()
  env  = build_env(proc)
  port = proc.code_server_port || 8080
  path = proc.code_server_path || "."
  expanded_path = Path.expand(path)

  case NovaSupervisor.BundledTools.resolve_code_server() do
    {:error, reason} ->
      {:error, reason}

    {:ok, cs_bin} ->
          exec_opts = [
            :monitor, # 💡 FIX: Use :monitor
            {:cd, expanded_path},
            {:env, env},
            {:stdout, fn _, _, data -> send(caller, {:cs_stdout, self(), data}) end},
            {:stderr, fn _, _, data -> send(caller, {:cs_stdout, self(), "[ERR] #{data}"}) end}
          ]

      case :exec.run([cs_bin, "--auth", "none", "--port", to_string(port), "."], exec_opts) do
        {:ok, _, os_pid} -> {:ok, os_pid}
        {:error, reason} -> {:error, inspect(reason)}
      end
  end
end

  # ── Private helpers ───────────────────────────────────────────────────────

  defp build_env(proc) do
    base       = [{"NOVA_BUS_PROJECT_NAME", proc.project_name}]
    from_vars  = Enum.map(proc.env_vars,    fn {k, v} -> {to_string(k), to_string(v)} end)
    from_zones = Enum.map(proc.zone_env_map, fn {k, v} -> {to_string(k), to_string(v)} end)
    base ++ from_vars ++ from_zones
  end

  defp append_log(state, line) do
    lines = [line | state.log_lines] |> Enum.take(100)
    %{state | log_lines: lines}
  end

  defp broadcast(proc, msg) do
    Phoenix.PubSub.broadcast(
      NovaSupervisor.PubSub,
      "process:#{proc.project_name}:#{proc.id}",
      msg
    )
  end
end
