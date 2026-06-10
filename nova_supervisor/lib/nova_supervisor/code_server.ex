defmodule NovaSupervisor.CodeServer do
  use GenServer

  defstruct [:proc, :os_pid, log_lines: []]

  def start(proc) do
    GenServer.start(__MODULE__, proc, name: via(proc.project_name, proc.id))
  end

  def stop(project_name, proc_id) do
    case GenServer.whereis(via(project_name, proc_id)) do
      nil -> :ok
      pid -> GenServer.stop(pid)
    end
  end

  def get_state(project_name, proc_id) do
    case GenServer.whereis(via(project_name, proc_id)) do
      nil -> %{status: :stopped, log_lines: []}
      pid -> GenServer.call(pid, :get_state)
    end
  end

  defp via(project_name, proc_id) do
    {:via, Registry, {NovaSupervisor.Registry, {:code_server, project_name, proc_id}}}
  end

  @impl true
  def init(proc) do
    send(self(), :launch)
    {:ok, %__MODULE__{proc: proc}}
  end

  @impl true
def handle_info(:launch, state) do
  port = state.proc.code_server_port || 8080
  path = state.proc.code_server_path || "."
  expanded_path = Path.expand(path)

  env_vars = build_env(state.proc)
  env = [{"PATH", "#{System.get_env("PATH") || ""}:/snap/bin:/usr/local/bin"} | env_vars]

  case NovaSupervisor.BundledTools.resolve_code_server() do
    {:error, reason} ->
      send(self(), {:stdout, "[FATAL] #{reason}"})
      {:noreply, state}

    {:ok, cs_bin} ->
      exec_opts = [
        {:cd, expanded_path},
        {:env, env},
        {:stdout, fn _, _, data -> send(self(), {:stdout, data}) end},
        {:stderr, fn _, _, data -> send(self(), {:stdout, "[ERR] #{data}"}) end},
        :monitor
      ]

      case :exec.run([cs_bin, "--auth", "none", "--port", to_string(port), "."], exec_opts) do
        {:ok, _pid, os_pid} ->
          send(self(), {:stdout, "[Nova] code-server started on port #{port} in #{expanded_path}"})
          broadcast(state.proc)
          {:noreply, %{state | os_pid: os_pid}}
        {:error, reason} ->
          send(self(), {:stdout, "[FATAL] Failed to start: #{inspect(reason)}"})
          {:noreply, state}
      end
  end
end

  @impl true
  def handle_info({:stdout, data}, state) do
    line = String.trim(data)
    lines = [line | state.log_lines] |> Enum.take(20)
    broadcast(state.proc)
    {:noreply, %{state | log_lines: lines}}
  end

  # erlexec natively sends this when the process stops/dies
  @impl true
  def handle_info({:DOWN, _os_pid, :process, _pid, _reason}, state) do
    send(self(), {:stdout, "[Nova] code-server stopped."})
    broadcast(state.proc)
    {:stop, :normal, state}
  end

  @impl true
  def handle_call(:get_state, _from, state) do
    status = if state.os_pid, do: :running, else: :stopped
    {:reply, %{status: status, log_lines: state.log_lines}, state}
  end

  @impl true
  def terminate(_reason, state) do
    if state.os_pid, do: :exec.stop(state.os_pid)
    :ok
  end

  defp build_env(proc) do
    base       = [{"NOVA_BUS_PROJECT_NAME", proc.project_name}]
    from_vars  = Enum.map(proc.env_vars || %{}, fn {k, v} -> {to_string(k), to_string(v)} end)
    from_zones = Enum.map(proc.zone_env_map || %{}, fn {k, v} -> {to_string(k), to_string(v)} end)
    base ++ from_vars ++ from_zones
  end

  defp broadcast(proc) do
    Phoenix.PubSub.broadcast(NovaSupervisor.PubSub, "project:#{proc.project_name}", :state_updated)
  end
end
