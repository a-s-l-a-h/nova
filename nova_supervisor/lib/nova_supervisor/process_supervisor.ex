defmodule NovaSupervisor.ProcessSupervisor do
  use DynamicSupervisor

  def start_link(_opts) do
    DynamicSupervisor.start_link(__MODULE__, [], name: __MODULE__)
  end

  @impl true
  def init(_opts) do
    DynamicSupervisor.init(strategy: :one_for_one)
  end

  def start_worker(%NovaSupervisor.ProcessSchema{} = proc) do
    key = {:process_worker, proc.project_name, proc.id}
    case Registry.lookup(NovaSupervisor.Registry, key) do
      [{_pid, _}] -> {:error, :already_running}
      [] ->
        via = {:via, Registry, {NovaSupervisor.Registry, key}}
        DynamicSupervisor.start_child(__MODULE__, {NovaSupervisor.ProcessWorker, {proc, via}})
    end
  end

  def stop_worker(project_name, proc_id) do
    key = {:process_worker, project_name, proc_id}
    case Registry.lookup(NovaSupervisor.Registry, key) do
      [{pid, _}] -> DynamicSupervisor.terminate_child(__MODULE__, pid)
      [] -> {:error, :not_running}
    end
  end

  def worker_pid(project_name, proc_id) do
    case Registry.lookup(NovaSupervisor.Registry, {:process_worker, project_name, proc_id}) do
      [{pid, _}] -> {:ok, pid}
      [] -> {:error, :not_found}
    end
  end

  def running_workers(project_name) do
    Registry.select(NovaSupervisor.Registry, [
      {{{:process_worker, project_name, :"$1"}, :"$2", :_}, [], [{{:"$1", :"$2"}}]}
    ])
  end
end