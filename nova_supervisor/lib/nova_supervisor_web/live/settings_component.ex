defmodule NovaSupervisorWeb.SettingsComponent do
  use NovaSupervisorWeb, :live_component

  @impl true
  def render(assigns) do
    ~H"""
    <form phx-submit="save_settings">
      <div class="grid">
        <label>Log Level
          <select name="log_level">
            <%= for lvl <- ~w(trace debug info warn error) do %>
              <option value={lvl} selected={@project.log_level == lvl}><%= lvl %></option>
            <% end %>
          </select>
        </label>
        <label>Log Path
          <input name="log_path" value={@project.log_path} />
        </label>
      </div>
      <div class="grid">
        <label>Manager Binary Path
          <input name="manager_path" value={@project.manager_path} placeholder="./nova_bus_manager" />
        </label>
        <label>Metrics Interval (ms)
          <input name="metrics_interval_ms" type="number" value={@project.metrics_interval_ms} />
        </label>
      </div>
      <fieldset class="flex-gap mb-1">
        <label>
          <input type="checkbox" name="metrics_enabled" value="true" checked={@project.metrics_enabled} role="switch" />
          Enable Metrics
        </label>
        <label>
          <input type="checkbox" name="auto_start" value="true" checked={@project.auto_start} role="switch" />
          Auto-start on boot
        </label>
      </fieldset>
      <button type="submit">💾 Save Settings</button>
    </form>
    """
  end
end
