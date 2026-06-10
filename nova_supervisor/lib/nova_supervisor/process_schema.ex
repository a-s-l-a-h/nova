defmodule NovaSupervisor.ProcessSchema do
  alias NovaSupervisor.MnesiaStore

  defstruct [
    :id, :project_name, :display_name, :command,
    env_vars: %{}, zone_env_map: %{}, run_order: 0,
    auto_start: true, run_in_terminal: false,
    # Code Server sub-card fields
    code_server_enabled: false,
    code_server_port: 8080,
    code_server_path: "."
  ]

  def to_record(%__MODULE__{} = p) do
    {:ns_processes, p.id, p.project_name, p.display_name, p.command,
     p.env_vars, p.zone_env_map, p.run_order, p.auto_start, p.run_in_terminal,
     p.code_server_port, p.code_server_path} # <--- SAVES TO DB
  end

  # Reads OLD database rows (before we added the new fields) to prevent crashes
  def from_record({:ns_processes, id, project_name, display_name, command,
                   env_vars, zone_env_map, run_order, auto_start, run_in_terminal}) do
    %__MODULE__{
      id: id, project_name: project_name, display_name: display_name,
      command: command, env_vars: env_vars, zone_env_map: zone_env_map,
      run_order: run_order, auto_start: auto_start, run_in_terminal: run_in_terminal,
      code_server_enabled: false,
      code_server_port: 8080,
      code_server_path: "."
    }
  end

  # Reads NEW database rows (with the fields included)
  def from_record({:ns_processes, id, project_name, display_name, command,
                   env_vars, zone_env_map, run_order, auto_start, run_in_terminal,
                   code_server_port, code_server_path}) do
    %__MODULE__{
      id: id, project_name: project_name, display_name: display_name,
      command: command, env_vars: env_vars, zone_env_map: zone_env_map,
      run_order: run_order, auto_start: auto_start, run_in_terminal: run_in_terminal,
      code_server_enabled: true,
      code_server_port: code_server_port,
      code_server_path: code_server_path
    }
  end

  def get(id) do
    case MnesiaStore.dirty_read(:ns_processes, id) do
      nil -> nil
      record -> from_record(record)
    end
  end

  def all_for_project(project_name) do
    MnesiaStore.dirty_all(:ns_processes)
    |> Enum.map(&from_record/1)
    |> Enum.filter(&(&1.project_name == project_name))
    |> Enum.sort_by(&{&1.run_order, &1.id})
  end

  def upsert(%__MODULE__{} = proc) do
    id = proc.id || System.unique_integer([:positive])
    MnesiaStore.dirty_write(:ns_processes, to_record(%{proc | id: id}))
    {:ok, id}
  end

  def delete(id) do
    MnesiaStore.dirty_delete(:ns_processes, id)
    :ok
  end
end
