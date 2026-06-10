defmodule NovaSupervisor.ProjectSchema do
  alias NovaSupervisor.MnesiaStore

  defstruct [
    :name,
    log_level: "info",
    log_path: "./logs/novabus/zones.log",
    metrics_enabled: false,
    metrics_interval_ms: 1000,
    zones: %{},
    permissions: %{},
    auto_start: false,
    manager_path: "./nova_bus_manager"
  ]

  def to_record(%__MODULE__{} = p) do
    {:ns_projects, p.name, p.log_level, p.log_path, p.metrics_enabled,
     p.metrics_interval_ms, p.zones, p.permissions, p.auto_start, p.manager_path}
  end

  def from_record({:ns_projects, name, log_level, log_path, metrics_enabled,
                   metrics_interval_ms, zones, permissions, auto_start, manager_path}) do
    %__MODULE__{
      name: name, log_level: log_level, log_path: log_path,
      metrics_enabled: metrics_enabled, metrics_interval_ms: metrics_interval_ms,
      zones: zones, permissions: permissions, auto_start: auto_start,
      manager_path: manager_path
    }
  end

  def get(name) do
    case MnesiaStore.dirty_read(:ns_projects, name) do
      nil -> nil
      record -> from_record(record)
    end
  end

  def all do
    MnesiaStore.dirty_all(:ns_projects)
    |> Enum.map(&from_record/1)
  end

  def upsert(%__MODULE__{} = project) do
    MnesiaStore.dirty_write(:ns_projects, to_record(project))
    :ok
  end

  def delete(name) do
    MnesiaStore.dirty_delete(:ns_projects, name)
    :ok
  end
end