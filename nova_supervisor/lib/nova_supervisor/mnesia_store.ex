defmodule NovaSupervisor.MnesiaStore do
  require Logger

  @tables [
    {:ns_projects, [
      :name, :log_level, :log_path, :metrics_enabled,
      :metrics_interval_ms, :zones, :permissions, :auto_start,
      :manager_path
    ]},
    {:ns_processes, [
      :id, :project_name, :display_name, :command,
      :env_vars, :zone_env_map, :run_order, :auto_start, :run_in_terminal,
      :code_server_port, :code_server_path
    ]}
  ]

  def init do
    node = node()

    # Store Mnesia data next to the executable
    data_dir =
      case :init.get_argument(:burrito_erts_dir) do
        {:ok, [[dir | _]]} ->
          # Running as a Burrito binary - go up to the install dir
          Path.join([dir, "..", "nova_data"]) |> Path.expand()
        :error ->
          # Dev/normal mix run - use project directory
          Path.join(File.cwd!(), "nova_data")
      end

    File.mkdir_p!(data_dir)
    Application.put_env(:mnesia, :dir, String.to_charlist(data_dir))

    :application.stop(:mnesia)
    :mnesia.create_schema([node])
    :mnesia.start()

    Enum.each(@tables, fn {table, attrs} ->
      case :mnesia.create_table(table, [
        attributes: attrs,
        disc_copies: [node],
        type: :set
      ]) do
        {:atomic, :ok} -> Logger.info("Mnesia table #{table} created")
        {:aborted, {:already_exists, _}} -> :ok
        err -> Logger.error("Mnesia table #{table} error: #{inspect(err)}")
      end
    end)

    :mnesia.wait_for_tables(Keyword.keys(@tables), 5_000)
  end

  def transaction(fun) do
    case :mnesia.transaction(fun) do
      {:atomic, result} -> {:ok, result}
      {:aborted, reason} -> {:error, reason}
    end
  end

  def dirty_read(table, key) do
    case :mnesia.dirty_read(table, key) do
      [] -> nil
      [record] -> record
    end
  end

  def dirty_write(table, record) do
    :mnesia.dirty_write(table, record)
  end

  def dirty_delete(table, key) do
    :mnesia.dirty_delete(table, key)
  end

  def dirty_all(table) do
    :mnesia.dirty_all_keys(table)
    |> Enum.map(&dirty_read(table, &1))
    |> Enum.filter(&(&1 != nil))
  end
end
