defmodule NovaSupervisorWeb.ProjectLive do
  use NovaSupervisorWeb, :live_view
  require Logger
  alias NovaSupervisor.{ProjectSchema, ProcessSchema}
  alias NovaSupervisor.{BusManager, BusManagerSupervisor, ProcessSupervisor}

  @impl true
  def mount(_params, _session, socket) do
    if connected?(socket) do
      Phoenix.PubSub.subscribe(NovaSupervisor.PubSub, "projects_updated")
    end
    {:ok, assign(socket, projects: ProjectSchema.all(), selected: nil, page: :welcome)}
  end

  @impl true
  def handle_params(%{"name" => name}, _uri, socket) do
    project = ProjectSchema.get(name)

    if connected?(socket) && project do
      Phoenix.PubSub.subscribe(NovaSupervisor.PubSub, "project:#{name}")

      # Immediately request metrics so the Status page isn't blank on load
      if BusManagerSupervisor.running?(name) do
        BusManager.send_command(name, "GET_METRICS")
      end
    end

    {:noreply, assign(socket,
      selected: project,
      page: :project,
      tab: "settings",
      cmd_result: nil,
      log_lines: [],
      client_states: %{},
      latest_metrics: nil,
      selected_live_zone: nil, # Used for the clickable status buttons
      processes: ProcessSchema.all_for_project(name),
      _update_tick: 0
    )}
  end

  def handle_params(_params, _uri, socket) do
    {:noreply, assign(socket, page: :welcome, selected: nil)}
  end

  # --- SIDEBAR & PROJECT MANAGEMENT ---

  @impl true
  def handle_event("select_project", %{"name" => name}, socket) do
    {:noreply, push_patch(socket, to: ~p"/projects/#{name}")}
  end

  def handle_event("create_project", %{"name" => name}, socket) when name != "" do
    proj = %ProjectSchema{name: name}
    ProjectSchema.upsert(proj)
    {:noreply, assign(socket, projects: ProjectSchema.all())}
  end

  def handle_event("delete_project", %{"name" => name}, socket) do
    BusManagerSupervisor.stop_manager(name)
    ProjectSchema.delete(name)
    {:noreply, push_patch(socket, to: ~p"/")}
  end

  def handle_event("start_supervisor", _, socket) do
    project = socket.assigns.selected
    Logger.info("[GUI] Attempting to start supervisor for project #{project.name}")

    result = case BusManagerSupervisor.start_manager(project) do
      {:ok, _pid} ->
        {true, "Supervisor started successfully."}
      {:error, :already_running} ->
        {true, "Supervisor is already running."}
      {:error, reason} ->
        {false, "Failed to start: #{inspect(reason)}"}
    end

    {:noreply, assign(socket, cmd_result: result, _update_tick: System.unique_integer())}
  end


  def handle_event("stop_supervisor", _, socket) do
    # 1. Grab the name into a variable first!
    proj_name = socket.assigns.selected.name

    # 2. Stop the Rust manager daemon
    BusManagerSupervisor.stop_manager(proj_name)

    # 3. Stop all associated background/terminal processes
    NovaSupervisor.ProcessSupervisor.running_workers(proj_name)
    |> Enum.each(fn {proc_id, _pid} ->
      NovaSupervisor.ProcessSupervisor.stop_worker(proj_name, proc_id)
    end)

    # 4. Update UI tick to switch to "Start"
    {:noreply, assign(socket, cmd_result: {true, "Stopped."}, _update_tick: System.unique_integer())}
  end

  # --- TAB SWITCHING & SETTINGS ---

  def handle_event("set_tab", %{"tab" => tab}, socket) do
    # Fetch metrics immediately when switching to the Status tab
    if tab == "status" && BusManagerSupervisor.running?(socket.assigns.selected.name) do
      BusManager.send_command(socket.assigns.selected.name, "GET_METRICS")
    end
    {:noreply, assign(socket, tab: tab)}
  end

  def handle_event("save_settings", params, socket) do
    proj = socket.assigns.selected
    updated = %{proj |
      log_level: params["log_level"] || proj.log_level,
      log_path: params["log_path"] || proj.log_path,
      metrics_enabled: params["metrics_enabled"] == "true",
      metrics_interval_ms: String.to_integer(params["metrics_interval_ms"] || "1000"),
      auto_start: params["auto_start"] == "true",
      manager_path: params["manager_path"] || proj.manager_path
    }
    ProjectSchema.upsert(updated)
    {:noreply, assign(socket, selected: updated, cmd_result: {true, "Settings saved."})}
  end

  # --- PROCESS MANAGEMENT ---

  # --- PROCESS MANAGEMENT ---

  def handle_event("add_process", params, socket) do
    proj = socket.assigns.selected
    proc = %ProcessSchema{
      project_name: proj.name,
      display_name: params["display_name"],
      # Safely fallback if command is empty/not provided
      command: params["command"] || "",
      run_order: String.to_integer(params["run_order"] || "1"),
      auto_start: params["auto_start"] == "true",
      run_in_terminal: params["run_in_terminal"] == "true"
    }
    ProcessSchema.upsert(proc)
    {:noreply, assign(socket, processes: ProcessSchema.all_for_project(proj.name))}
  end

  # NEW: Handle editing an existing process
  def handle_event("update_process", params, socket) do
    proc_id = String.to_integer(params["proc_id"])
    proc = ProcessSchema.get(proc_id)

    if proc do
      updated_proc = %{proc |
        display_name: params["display_name"],
        command: params["command"] || "",
        run_order: String.to_integer(params["run_order"] || "1"),
        auto_start: params["auto_start"] == "true",
        run_in_terminal: params["run_in_terminal"] == "true"
      }
      ProcessSchema.upsert(updated_proc)
      proj = socket.assigns.selected
      {:noreply, assign(socket,
        processes: ProcessSchema.all_for_project(proj.name),
        cmd_result: {true, "Process '#{updated_proc.display_name}' updated."}
      )}
    else
      {:noreply, socket}
    end
  end

  ## ─────────────────────────────────────────────────────────────────────────
## PATCH: add these handle_event/3 clauses to project_live.ex
## Place them alongside the existing "delete_process", "run_process" etc.
## ─────────────────────────────────────────────────────────────────────────

  # ── Environment variable management ──────────────────────────────────────

  def handle_event("add_env_var", %{"proc_id" => id, "env_key" => key, "env_val" => val}, socket) do
    key = String.trim(key)
    val = String.trim(val)
    if key == "" do
      {:noreply, socket}
    else
      proc_id = String.to_integer(id)
      proc    = NovaSupervisor.ProcessSchema.get(proc_id)
      if proc do
        updated_vars = Map.put(proc.env_vars || %{}, key, val)
        NovaSupervisor.ProcessSchema.upsert(%{proc | env_vars: updated_vars})
        proj = socket.assigns.selected
        {:noreply, assign(socket, processes: NovaSupervisor.ProcessSchema.all_for_project(proj.name))}
      else
        {:noreply, socket}
      end
    end
  end

  def handle_event("remove_env_var", %{"proc_id" => id, "key" => key}, socket) do
    proc_id = String.to_integer(id)
    proc    = NovaSupervisor.ProcessSchema.get(proc_id)
    if proc do
      updated_vars = Map.delete(proc.env_vars || %{}, key)
      NovaSupervisor.ProcessSchema.upsert(%{proc | env_vars: updated_vars})
      proj = socket.assigns.selected
      {:noreply, assign(socket, processes: NovaSupervisor.ProcessSchema.all_for_project(proj.name))}
    else
      {:noreply, socket}
    end
  end

  # ── Code Server config ────────────────────────────────────────────────────

  def handle_event("save_code_server_config", %{"proc_id" => id, "cs_port" => port_str, "cs_path" => path}, socket) do
    proc_id = String.to_integer(id)
    proc    = NovaSupervisor.ProcessSchema.get(proc_id)
    if proc do
      port = case Integer.parse(port_str) do
        {p, _} when p > 0 -> p
        _ -> 8080
      end
      NovaSupervisor.ProcessSchema.upsert(%{proc | code_server_port: port, code_server_path: path})
      proj = socket.assigns.selected
      {:noreply, assign(socket,
        processes: NovaSupervisor.ProcessSchema.all_for_project(proj.name),
        cmd_result: {true, "Code-server config saved for #{proc.display_name}."}
      )}
    else
      {:noreply, socket}
    end
  end

  # ── Code Server process control ───────────────────────────────────────────

  # ── Code Server process control ───────────────────────────────────────────

  # ── Code Server process control ───────────────────────────────────────────

# ── Code Server process control ───────────────────────────────────────────

  def handle_event("start_code_server", %{"id" => id}, socket) do
    proc = NovaSupervisor.ProcessSchema.get(String.to_integer(id))
    if proc do
      NovaSupervisor.CodeServer.start(proc)
    end
    {:noreply, assign(socket, cmd_result: {true, "code-server launched!"}, _update_tick: System.unique_integer())}
  end

  def handle_event("stop_code_server", %{"id" => id}, socket) do
    proj = socket.assigns.selected
    NovaSupervisor.CodeServer.stop(proj.name, String.to_integer(id))
    {:noreply, assign(socket, cmd_result: {true, "code-server stopped."}, _update_tick: System.unique_integer())}
  end



  def handle_event("delete_process", %{"id" => id}, socket) do
    ProcessSchema.delete(String.to_integer(id))
    proj = socket.assigns.selected
    {:noreply, assign(socket, processes: ProcessSchema.all_for_project(proj.name))}
  end

  def handle_event("run_process", %{"id" => id}, socket) do
    proj = socket.assigns.selected
    proc = ProcessSchema.get(String.to_integer(id))

    if proc do
      # SAFETY: Prevent attempting to run an empty command
      if String.trim(proc.command || "") == "" do
        {:noreply, assign(socket, cmd_result: {false, "Cannot start process: command is empty."})}
      else
        if BusManagerSupervisor.running?(proj.name) do
          ProcessSupervisor.start_worker(proc)
          {:noreply, socket}
        else
          # 💡 FIX: Show an error message instead of silently failing!
          {:noreply, assign(socket, cmd_result: {false, "⚠️ Cannot start process: The Supervisor Manager is stopped! Click '▶ Start' at the top of the page first."})}
        end
      end
    else
      {:noreply, socket}
    end
  end

  def handle_event("run_all_processes", _, socket) do
    proj = socket.assigns.selected

    if BusManagerSupervisor.running?(proj.name) do
      # 1. Filter and sort by run_order exactly like the auto-boot logic
      processes =
        socket.assigns.processes
        |> Enum.filter(& &1.auto_start)
        # NEW SAFETY: Ignore processes that do not have a command set yet
        |> Enum.filter(& String.trim(&1.command || "") != "")
        |> Enum.sort_by(&{&1.run_order, &1.id})

      # 2. Spawn a background Task so the Web UI doesn't freeze while waiting!
      Task.start(fn ->
        Enum.each(processes, fn proc ->
          ProcessSupervisor.start_worker(proc)

          # 3. Wait up to 15 seconds for this process to report ready/idle
          # before starting the next one in the chain (75 polls x 200ms = 15s timeout)
          Enum.reduce_while(1..75, nil, fn _, _ ->
            Process.sleep(200)
            state = BusManager.get_state(proj.name)

            client_status =
              state &&
              get_in(state.client_states, [proc.display_name, :status])

            if client_status in ["ready", "idle"] do
              {:halt, :ok}
            else
              {:cont, nil}
            end
          end)
        end)
      end)
    end

    {:noreply, socket}
  end

  def handle_event("stop_process", %{"id" => id}, socket) do
    proj = socket.assigns.selected
    ProcessSupervisor.stop_worker(proj.name, String.to_integer(id))
    {:noreply, socket}
  end



  # --- ZONES & PERMISSIONS ---

  def handle_event("add_zone", params, socket) do
    proj = socket.assigns.selected
    zone_name = params["zone_name"]

    # FIX: Properly prune ttl_ms if it is 0
    zone_cfg = %{
      "size" => String.to_integer(params["size"] || "1048576"),
      "blackboard" => params["blackboard"] == "true"
    }
    ttl = String.to_integer(params["ttl_ms"] || "0")
    zone_cfg = if ttl > 0, do: Map.put(zone_cfg, "ttl_ms", ttl), else: zone_cfg

    zones = Map.put(proj.zones, zone_name, zone_cfg)
    updated = %{proj | zones: zones}
    ProjectSchema.upsert(updated)

    if BusManagerSupervisor.running?(proj.name) do
      BusManager.send_command(proj.name, "CREATE_ZONE #{zone_name} #{Jason.encode!(zone_cfg)}")
    end
    {:noreply, assign(socket, selected: updated)}
  end

  def handle_event("delete_zone", %{"zone" => zone}, socket) do
    proj = socket.assigns.selected
    zones = Map.delete(proj.zones, zone)
    updated = %{proj | zones: zones}
    ProjectSchema.upsert(updated)
    if BusManagerSupervisor.running?(proj.name) do
      BusManager.send_command(proj.name, "DESTROY #{zone}")
    end
    {:noreply, assign(socket, selected: updated)}
  end

  def handle_event("apply_permission", params, socket) do
    proj = socket.assigns.selected
    %{"proc_name" => pname, "zone" => zone, "level" => level} = params

    # Safely create nested map if it does not exist
    perms = Map.update(proj.permissions, pname, %{zone => level}, fn existing_rules ->
      Map.put(existing_rules, zone, level)
    end)

    updated = %{proj | permissions: perms}
    ProjectSchema.upsert(updated)

    if BusManagerSupervisor.running?(proj.name) do
      BusManager.send_command(proj.name, "PERMISSION_UPDATE #{pname} #{zone} #{level}")
    end

    {:noreply, assign(socket, selected: updated)}
  end

  def handle_event("revoke_permission", %{"proc_name" => pname, "zone" => zone}, socket) do
    proj = socket.assigns.selected
    perms = proj.permissions

    # Remove the zone from the process's permissions map
    updated_proc_rules = Map.get(perms, pname, %{}) |> Map.delete(zone)

    # If the process has no more rules left, remove the process entirely from the map
    updated_perms = if map_size(updated_proc_rules) == 0 do
      Map.delete(perms, pname)
    else
      Map.put(perms, pname, updated_proc_rules)
    end

    updated = %{proj | permissions: updated_perms}
    ProjectSchema.upsert(updated)

    if BusManagerSupervisor.running?(proj.name) do
      BusManager.send_command(proj.name, "PERMISSION_UPDATE #{pname} #{zone} deny")
    end

    {:noreply, assign(socket, selected: updated)}
  end

  # --- STATUS & LIVE DATA ---

  def handle_event("refresh_status", _, socket) do
    proj = socket.assigns.selected
    if BusManagerSupervisor.running?(proj.name) do
      BusManager.send_command(proj.name, "GET_METRICS")
    end
    {:noreply, socket}
  end

  def handle_event("select_live_zone", %{"zone" => zone_name}, socket) do
    # Ask manager for fresh data so the detailed view is accurate
    if BusManagerSupervisor.running?(socket.assigns.selected.name) do
      BusManager.send_command(socket.assigns.selected.name, "GET_METRICS")
    end

    # If the user clicked "Close", zone_name will be empty
    zone = if zone_name == "", do: nil, else: zone_name
    {:noreply, assign(socket, selected_live_zone: zone)}
  end

  # --- PUBSUB HANDLERS ---

  @impl true
  def handle_info(:state_updated, socket) do
    # When BusManager signals a client changed state or reported a FAULT,
    # we force a re-render. Since StatusComponent fetches the state on render,
    # it will instantly display the update.
    {:noreply, assign(socket, _update_tick: System.unique_integer())}
  end

  @impl true
  def handle_info({:log, line}, socket) do
    lines = [line | (socket.assigns[:log_lines] || [])] |> Enum.take(40)
    {:noreply, assign(socket, log_lines: lines)}
  end

  def handle_info({:metrics, json}, socket) do
    {:noreply, assign(socket, latest_metrics: json)}
  end

  def handle_info(_, socket), do: {:noreply, socket}

  # --- RENDER ---

  @impl true
  def render(assigns) do
    ~H"""
    <div class="app-container">
      <!-- Sidebar -->
      <aside class="app-sidebar" id="app-sidebar">
        <div class="sidebar-brand">
          <h2>Nova</h2>
          <p>Supervisor</p>
        </div>
        <nav>
          <ul>
            <%= for proj <- @projects do %>
              <li>
                <a href="#" phx-click="select_project" phx-value-name={proj.name}
                   class={if @selected && @selected.name == proj.name, do: "contrast", else: ""}>
                  <span class={"status-dot #{if (assigns[:_update_tick] || true) && BusManagerSupervisor.running?(proj.name), do: "on", else: ""}"}></span>
                  <%= proj.name %>
                </a>
              </li>
            <% end %>
          </ul>
        </nav>
        <div class="sidebar-footer">
          <form phx-submit="create_project" class="flex-gap-sm">
            <input name="name" placeholder="New project..." style="margin:0; flex:1;" required />
            <button type="submit" style="width:auto; margin:0; padding: 8px 12px;">+</button>
          </form>
        </div>
      </aside>

      <!-- THE RESIZER BAR -->
      <div class="sidebar-resizer" id="sidebar-resizer"></div>

      <!-- Main Content -->
      <main class="app-main">
        <%= if @page == :welcome do %>
          <article>
            <h2>Welcome to Nova Supervisor</h2>
            <p>Select a project from the sidebar or create a new one.</p>
          </article>
        <% else %>
          <.live_component module={NovaSupervisorWeb.ProjectDetailComponent}
            id="project_detail"
            project={@selected}
            tab={@tab}
            processes={@processes}
            log_lines={@log_lines}
            cmd_result={@cmd_result}
            selected_live_zone={@selected_live_zone}
            update_tick={@_update_tick} />
        <% end %>
      </main>
    </div>
    """
  end
end
