defmodule NovaSupervisor.BusManagerSupervisor do
  use DynamicSupervisor
  require Logger

  def start_link(_opts) do
    DynamicSupervisor.start_link(__MODULE__, [], name: __MODULE__)
  end

  @impl true
  def init(_opts) do
    DynamicSupervisor.init(strategy: :one_for_one)
  end

  def start_manager(%NovaSupervisor.ProjectSchema{} = project) do
    via = via_name(project.name)
    case Registry.lookup(NovaSupervisor.Registry, {:bus_manager, project.name}) do
      [{_pid, _}] ->
        {:error, :already_running}
      [] ->
        spec = {NovaSupervisor.BusManager, {project, via}}
        DynamicSupervisor.start_child(__MODULE__, spec)
    end
  end

  def stop_manager(project_name) do
    case Registry.lookup(NovaSupervisor.Registry, {:bus_manager, project_name}) do
      [{pid, _}] -> DynamicSupervisor.terminate_child(__MODULE__, pid)
      [] -> {:error, :not_running}
    end
  end

  def manager_pid(project_name) do
    case Registry.lookup(NovaSupervisor.Registry, {:bus_manager, project_name}) do
      [{pid, _}] -> {:ok, pid}
      [] -> {:error, :not_running}
    end
  end

  def running?(project_name) do
    case Registry.lookup(NovaSupervisor.Registry, {:bus_manager, project_name}) do
      [{_pid, _}] -> true
      [] -> false
    end
  end

  defp via_name(project_name) do
    {:via, Registry, {NovaSupervisor.Registry, {:bus_manager, project_name}}}
  end
end