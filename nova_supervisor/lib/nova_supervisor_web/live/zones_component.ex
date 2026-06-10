defmodule NovaSupervisorWeb.ZonesComponent do
  use NovaSupervisorWeb, :live_component

  @impl true
  def render(assigns) do
    ~H"""
    <div>
      <%= for {zname, zcfg} <- @project.zones do %>
        <% # FIND EXISTING WRITER FOR THIS ZONE %>
        <% writer_proc = Enum.find_value(@project.permissions, fn {proc, rules} ->
             if Map.get(rules, zname) in ["read_write", "write_only"], do: proc, else: nil
           end) %>

        <article>
          <header class="flex-between">
            <strong>🟢 <%= zname %></strong>
            <button phx-click="delete_zone" phx-value-zone={zname} class="contrast" style="width: auto; padding: 0.25rem 0.75rem;">🗑 Delete</button>
          </header>
          <p class="text-muted">
            Size: <%= zcfg["size"] %> bytes | Blackboard: <%= zcfg["blackboard"] %> | TTL: <%= zcfg["ttl_ms"] || "none" %>ms
          </p>

          <hr/>
          <p class="text-muted">🔐 Permissions</p>

          <%= for {proc, rules} <- @project.permissions do %>
            <%= if level = Map.get(rules, zname) do %>
              <div class="flex-between mb-1">
                <span>
                  <%= if level in ["read_write", "write_only"], do: "👑", else: "👁" %>
                  <code><%= proc %></code> → <mark><%= level %></mark>
                </span>
                <a href="#" phx-click="revoke_permission"
                    phx-value-proc_name={proc} phx-value-zone={zname}
                    class="text-danger">Revoke</a>
              </div>
            <% end %>
          <% end %>

          <form phx-submit="apply_permission" class="flex-gap mt-1">
            <input type="hidden" name="zone" value={zname} />
            <input name="proc_name" placeholder="process name" style="margin:0;" required />
            <select name="level" style="margin:0;">
              <%= if is_nil(writer_proc) do %>
                <option value="read_write">read_write</option>
              <% end %>
              <option value="read_only">read_only</option>
              <option value="fake_data">fake_data</option>
              <option value="deny">deny</option>
            </select>
            <button type="submit" style="width:auto; margin:0;">Apply</button>
          </form>
        </article>
      <% end %>

      <!-- Create Zone Form -->
      <article>
        <header>➕ Create Zone</header>
        <form phx-submit="add_zone">
          <label>Zone name (e.g. camera_frames)
            <input name="zone_name" required />
          </label>
          <div class="grid">
            <label>Size (bytes)
              <input name="size" type="number" value="1048576" />
            </label>
            <label>TTL ms (0=none)
              <input name="ttl_ms" type="number" value="0" />
            </label>
          </div>
          <fieldset>
            <label>
              <input type="checkbox" name="blackboard" value="true" role="switch" />
              Blackboard Mode
            </label>
          </fieldset>
          <button type="submit">Save & Create Zone</button>
        </form>
      </article>
    </div>
    """
  end
end
