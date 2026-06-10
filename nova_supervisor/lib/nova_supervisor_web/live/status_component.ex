defmodule NovaSupervisorWeb.StatusComponent do
  use NovaSupervisorWeb, :live_component

  @impl true
  def render(assigns) do
    ~H"""
    <div>
      <div class="flex-between mb-1">
        <h3 style="margin: 0;">📡 Live Manager Status</h3>
        <button phx-click="refresh_status" class="primary outline" style="width: auto; padding: 0.25rem 0.75rem;">🔄 Refresh Data</button>
      </div>

      <!-- Connected Clients -->
      <article>
        <header>🖥 Connected IPC Clients</header>
        <% manager_state = get_manager_state(@project.name) %>
        <%= if manager_state && map_size(manager_state.client_states) > 0 do %>
          <ul>
            <%= for {name, state} <- manager_state.client_states do %>
              <li>
                <code><%= name %></code> - Status: <%= state.status %>
                <%= if state.fault do %>
                  <br/><span class="text-danger">⚠ FAULT: <%= state.fault %></span>
                <% end %>
              </li>
            <% end %>
          </ul>
        <% else %>
          <p class="text-muted">No IPC clients connected.</p>
        <% end %>
      </article>

      <!-- Live Zones (Interactive Buttons) -->
      <article>
        <header>📍 Live Zones (Shared Memory)</header>
        <% metrics_data = manager_state && parse_metrics(manager_state.latest_metrics) %>

        <%= if metrics_data && metrics_data != [] do %>
          <div class="flex-gap-sm mb-1" style="flex-wrap: wrap;">
            <%= for z <- metrics_data do %>
              <% z_name = if is_map(z), do: z["name"], else: z %>

              <button phx-click="select_live_zone" phx-value-zone={z_name}
                      class={if @selected_live_zone == z_name, do: "primary", else: "secondary outline"}
                      style="width: auto; padding: 0.25rem 0.75rem; margin: 0;">
                🟢 <%= z_name %>
              </button>
            <% end %>
          </div>

          <!-- Detailed View for Selected Zone -->
          <%= if @selected_live_zone do %>
            <% selected_data = Enum.find(metrics_data, fn z ->
                 (if is_map(z), do: z["name"], else: z) == @selected_live_zone
               end) %>

            <div class="p-4 bg-base-200 rounded" style="border-left: 4px solid var(--pico-primary-background);">
              <div class="flex-between">
                <strong>Live Details: <%= @selected_live_zone %></strong>
                <button phx-click="select_live_zone" phx-value-zone="" class="outline secondary" style="width: auto; border:none; padding:0;">✖ Close</button>
              </div>

              <%= if is_map(selected_data) do %>
                <ul style="margin-top: 0.5rem; margin-bottom: 0;">
                  <li><strong>State:</strong> <%= selected_data["state"] %></li>
                  <li><strong>Size:</strong> <%= selected_data["size_bytes"] %> bytes</li>
                  <li><strong>Active Readers:</strong> <%= selected_data["reader_count"] || 0 %></li>
                  <li><strong>Current Writer:</strong> <%= selected_data["writer_process"] || "None" %></li>
                  <li><strong>Last Write:</strong> <%= if selected_data["last_write_ns"] == 0, do: "Never", else: "Recently" %></li>
                </ul>
              <% else %>
                <p class="text-muted mt-1 mb-0">Detailed metrics not available. Enable "Metrics" in Settings tab for full telemetry.</p>
              <% end %>
            </div>
          <% end %>

        <% else %>
          <p class="text-muted">No live zones reported. Waiting for manager...</p>
        <% end %>
      </article>

      <!-- Manager Logs -->
      <article>
        <header>📜 Manager Logs</header>
        <pre><code><%= Enum.join(Enum.reverse(@log_lines), "\n") %></code></pre>
      </article>
    </div>
    """
  end

  defp get_manager_state(project_name) do
    NovaSupervisor.BusManager.get_state(project_name)
  end

  # Parses the metrics payload. Handles BOTH the simple strings from GET_METRICS
  # and the full JSON objects from the background reporter thread.
  defp parse_metrics(nil), do: []
  defp parse_metrics(json) do
    case Jason.decode(json) do
      {:ok, %{"manager_metrics" => %{"zones" => zones}}} when is_list(zones) ->
        zones # Full JSON objects from background thread
      {:ok, %{"zones" => zones}} ->
        zones # Simple strings from direct GET_METRICS call
      _ -> []
    end
  end
end
