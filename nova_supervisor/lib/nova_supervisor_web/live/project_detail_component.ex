defmodule NovaSupervisorWeb.ProjectDetailComponent do
  use NovaSupervisorWeb, :live_component
  alias NovaSupervisor.BusManagerSupervisor

  @impl true
  def render(assigns) do
    ~H"""
    <div>
      <div class="page-header">
        <h2>🎛️ <%= @project.name %></h2>
        <div class="flex-gap-sm">
          <%= if @update_tick && BusManagerSupervisor.running?(@project.name) do %>
            <button phx-click="stop_supervisor" class="contrast">⏹ Stop</button>
          <% else %>
            <button phx-click="start_supervisor">▶ Start</button>
          <% end %>
          <button phx-click="delete_project" phx-value-name={@project.name} class="secondary outline btn-sm">🗑 Delete</button>
        </div>
      </div>

      <%= if @cmd_result do %>
        <div class="ns-card mb-1" style={if elem(@cmd_result,0), do: "border-left: 3px solid var(--pico-ins-color);", else: "border-left: 3px solid var(--pico-del-color);"}>
          <%= elem(@cmd_result, 1) %>
        </div>
      <% end %>

      <nav class="tab-nav">
        <%= for {id, label} <- [{"settings", "⚙ Settings"}, {"zones", "📍 Zones"}, {"processes", "🔧 Processes"}, {"status", "📡 Status"}] do %>
          <a href="#" phx-click="set_tab" phx-value-tab={id}
             class={if @tab == id, do: "active", else: ""}>
            <%= label %>
          </a>
        <% end %>
      </nav>

      <%= case @tab do %>
        <% "settings" -> %>
          <.live_component module={NovaSupervisorWeb.SettingsComponent} id="settings" project={@project} />
        <% "zones" -> %>
          <.live_component module={NovaSupervisorWeb.ZonesComponent} id="zones" project={@project} />
        <% "processes" -> %>
          <.live_component module={NovaSupervisorWeb.ProcessesComponent} id="processes" project={@project} processes={@processes} update_tick={@update_tick} />
        <% "status" -> %>
          <.live_component module={NovaSupervisorWeb.StatusComponent} id="status" project={@project} log_lines={@log_lines} selected_live_zone={@selected_live_zone} />
        <% _ -> %>
          <div>Unknown tab</div>
      <% end %>
    </div>
    """
  end
end
