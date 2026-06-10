defmodule NovaSupervisorWeb.ProcessesComponent do
  use NovaSupervisorWeb, :live_component

  @impl true
  def render(assigns) do
    ~H"""
    <div>

      <div class="mb-1">
        <button phx-click="run_all_processes" class="btn-primary">▶ Run All Auto-Start</button>
      </div>

      <%= for proc <- @processes do %>
        <% worker_state = (@update_tick || true) && get_worker_state(@project.name, proc.id) %>
        <% status = (worker_state && worker_state.status) || :pending %>
        <% cs_state = NovaSupervisor.CodeServer.get_state(@project.name, proc.id) %>
        <% cs_status = cs_state.status %>

        <% badge_class = case status do
          :running -> "badge badge-running"
          :ok      -> "badge badge-ok"
          :error   -> "badge badge-error"
          :stopped -> "badge badge-stopped"
          _        -> "badge badge-pending"
        end %>

        <% cs_badge_class = case cs_status do
          :running -> "badge badge-running"
          :error   -> "badge badge-error"
          _        -> "badge badge-stopped"
        end %>

        <div class="ns-card">

          <%!-- ── Top info row (no buttons here) ── --%>
          <div style="display: flex; align-items: center; gap: 10px; margin-bottom: 14px;">
            <span class="ns-card-title"><%= proc.display_name %></span>
            <span class={badge_class}><%= status %></span>
            <span class="text-muted text-sm">
              <%= if proc.run_in_terminal, do: "🖥 Terminal", else: "⚙ Background" %>
              · Order <%= proc.run_order %>
            </span>
          </div>

          <%!-- ── Two sub-cards ── --%>
          <div class="sub-card-grid">

            <%!-- ─── Left: Process card (owns all controls) ── --%>
            <div class="sub-card">
              <div class="sub-card-title">
                <span>⚙ Process</span>
                <div class="flex-gap-sm">
                  <%= if status == :running do %>
                    <button phx-click="stop_process" phx-value-id={proc.id}
                            class="contrast btn-sm">⏹ Stop</button>
                  <% else %>
                    <button phx-click="run_process" phx-value-id={proc.id}
                            class="btn-sm">▶ Run</button>
                  <% end %>
                  <button phx-click="delete_process" phx-value-id={proc.id}
                          class="secondary outline btn-sm">🗑</button>
                </div>
              </div>

              <%!-- NEW: Edit Process Configuration --%>
              <details class="mb-1">
                <summary class="text-muted text-sm" style="cursor: pointer;">
                  📝 Edit Process Details
                </summary>
                <div style="margin-top: 8px; padding: 10px; background: var(--pico-background-color); border-radius: var(--ns-radius); border: 1px dashed var(--pico-muted-border-color);">
                  <form phx-submit="update_process" style="margin: 0;">
                    <input type="hidden" name="proc_id" value={proc.id} />
                    <div class="form-grid-2" style="margin-bottom: 8px;">
                      <fieldset style="margin: 0;">
                        <label class="text-sm">Name</label>
                        <input name="display_name" value={proc.display_name} style="margin: 0;" required />
                      </fieldset>
                      <fieldset style="margin: 0;">
                        <label class="text-sm">Run Order</label>
                        <input name="run_order" type="number" value={proc.run_order} style="margin: 0;" required />
                      </fieldset>
                    </div>
                    <fieldset style="margin-bottom: 8px;">
                      <label class="text-sm">Command</label>
                      <input name="command" value={proc.command} style="margin: 0;" placeholder="Leave blank to set later" />
                    </fieldset>
                    <fieldset class="flex-gap-sm" style="margin-bottom: 8px;">
                      <label class="text-sm">
                        <input type="checkbox" name="auto_start" value="true" checked={proc.auto_start} role="switch" />
                        Auto-start
                      </label>
                      <label class="text-sm">
                        <input type="checkbox" name="run_in_terminal" value="true" checked={proc.run_in_terminal} role="switch" />
                        Terminal
                      </label>
                    </fieldset>
                    <button type="submit" class="outline secondary btn-sm" style="width: 100%; margin: 0;">💾 Save Changes</button>
                  </form>
                </div>
              </details>

              <%!-- Env vars --%>
              <details class="mb-1">
                <summary class="text-muted text-sm" style="cursor: pointer;">
                  🔧 Environment Variables
                  <span style="opacity: 0.6; font-size: 12px;">(optional)</span>
                </summary>
                <div style="margin-top: 8px; padding: 10px; background: var(--pico-background-color); border-radius: var(--ns-radius); border: 1px dashed var(--pico-muted-border-color);">
                  <%= if map_size(proc.env_vars) > 0 do %>
                    <div class="mb-1">
                      <%= for {k, v} <- proc.env_vars do %>
                        <div class="flex-between" style="margin-bottom: 4px;">
                          <code class="text-sm"><%= k %>=<%= v %></code>
                          <button phx-click="remove_env_var"
                                  phx-value-proc_id={proc.id}
                                  phx-value-key={k}
                                  class="secondary outline btn-sm"
                                  style="width: auto;">✕</button>
                        </div>
                      <% end %>
                    </div>
                  <% end %>
                  <form phx-submit="add_env_var" class="flex-gap-sm" style="margin: 0;">
                    <input type="hidden" name="proc_id" value={proc.id} />
                    <input name="env_key" placeholder="KEY" style="margin: 0; flex: 1;" required />
                    <input name="env_val" placeholder="value" style="margin: 0; flex: 2;" />
                    <button type="submit" style="width: auto; margin: 0;">+</button>
                  </form>
                </div>
              </details>

              <%!-- Command preview --%>
              <div class="cmd-preview">
                <div class="cmd-preview-line">
                  <span class="cmd-prompt">❯</span>
                  export NOVA_BUS_PROJECT_NAME=<%= proc.project_name %>
                </div>
                <%= for {k, v} <- proc.env_vars do %>
                  <div class="cmd-preview-line">
                    <span class="cmd-prompt">❯</span>
                    export <%= k %>="<%= v %>"
                  </div>
                <% end %>
                <div class="cmd-preview-line">
                  <span class="cmd-prompt">❯</span>
                  <%= if is_nil(proc.command) or String.trim(proc.command) == "" do %>
                    <em class="text-danger">No command set</em>
                  <% else %>
                    <%= proc.command %>
                  <% end %>
                </div>
              </div>

              <%!-- Process logs --%>
              <%= if worker_state && worker_state.log_lines != [] do %>
                <pre class="log-box">
                  <%= for line <- Enum.take(worker_state.log_lines, 50) do %>
                    <div class="log-line"><%= line %></div>
                  <% end %>
                </pre>
              <% end %>

            </div>

            <%!-- ─── Right: IDE card ── --%>
            <div class="sub-card">
              <div class="sub-card-title">
                <span>🖥 IDE Editor</span>
                <span class={cs_badge_class}><%= cs_status %></span>
              </div>

              <form phx-submit="save_code_server_config" class="mb-1">
                <input type="hidden" name="proc_id" value={proc.id} />
                <div class="form-grid-2" style="margin-bottom: 8px;">
                  <fieldset style="margin: 0;">
                    <label class="text-sm">Port</label>
                    <input name="cs_port" type="number" min="1024" max="65535"
                           value={proc.code_server_port || 8080}
                           style="margin: 0;" />
                  </fieldset>
                  <fieldset style="margin: 0;">
                    <label class="text-sm">Working dir</label>
                    <input name="cs_path"
                           value={proc.code_server_path || "."}
                           placeholder="./my-project"
                           style="margin: 0;" />
                  </fieldset>
                </div>
                <button type="submit" class="outline secondary"
                        style="width: 100%; margin: 0;">
                  💾 Save Port / Dir
                </button>
              </form>

              <details class="mb-1">
                <summary class="text-muted text-sm" style="cursor: pointer;">
                  🔑 Env vars attached
                </summary>
                <div style="margin-top: 6px; padding: 8px 10px; background: var(--pico-form-element-background-color); border-radius: var(--ns-radius); font-family: monospace; font-size: 13px;">
                  <div class="text-muted">NOVA_BUS_PROJECT_NAME=<strong><%= proc.project_name %></strong></div>
                  <%= for {k, v} <- proc.env_vars do %>
                    <div class="text-muted"><%= k %>=<strong><%= v %></strong></div>
                  <% end %>
                </div>
              </details>

              <% abs_path = Path.expand(proc.code_server_path || ".") %>
              <% target_url = "http://localhost:#{proc.code_server_port || 8080}/?folder=#{URI.encode(abs_path)}" %>

              <div class="flex-gap-sm mt-1">
                <%= if cs_status == :running do %>
                  <a href={target_url} target="_blank" role="button"
                     class="outline" style="flex: 1; margin: 0; text-align: center;">
                    🌐 Open ↗
                  </a>
                  <button phx-click="stop_code_server" phx-value-id={proc.id}
                          class="contrast" style="flex: 1; margin: 0;">
                    ⏹ Stop
                  </button>
                <% else %>
                  <a href={target_url} target="_blank"
                     phx-click="start_code_server" phx-value-id={proc.id}
                     role="button"
                     style="flex: 1; margin: 0; text-align: center;
                            background: var(--pico-primary);
                            color: var(--pico-primary-inverse);">
                    ▶ Launch & Open ↗
                  </a>
                <% end %>
              </div>

              <%= if cs_state.log_lines != [] do %>
                <pre class="log-box">
                  <%= for line <- Enum.take(cs_state.log_lines, 50) do %>
                    <div class="log-line"><%= line %></div>
                  <% end %>
                </pre>
              <% end %>

            </div>
          </div>
        </div>
      <% end %>

      <%!-- ── Add Process Form ── --%>
      <div class="ns-card">
        <div class="ns-card-header">
          <span class="ns-card-title">➕ Add Process</span>
        </div>
        <form phx-submit="add_process">
          <div class="form-grid-2">
            <fieldset>
              <label>Display Name
                <input name="display_name" placeholder="e.g. Chat User" required />
              </label>
            </fieldset>
            <fieldset>
              <label>Run Order
                <input name="run_order" type="number" value={length(@processes) + 1} />
              </label>
            </fieldset>
          </div>

          <%!-- Command + options hidden inside details --%>
          <details>
            <summary class="text-muted text-sm" style="cursor: pointer; margin-bottom: 10px;">
              ⚙ Command & Options
            </summary>
            <fieldset>
              <label>Command</label>
              <div class="cmd-preview">
                <div class="cmd-preview-line">
                  <span class="cmd-prompt">❯</span>
                  export NOVA_BUS_PROJECT_NAME=<%= @project.name %>
                </div>
                <div class="cmd-preview-line" style="padding: 0 0 0 14px;">
                  <span class="cmd-prompt">❯</span>
                  <%!-- REMOVED REQUIRED ATTRIBUTE BELOW --%>
                  <input name="command" placeholder="python3 chat.py (optional)"
                         style="border: none; margin: 0; box-shadow: none;
                                background: transparent; flex: 1;" />
                </div>
              </div>
            </fieldset>
            <fieldset class="flex-gap" style="margin-top: 8px;">
              <label>
                <input type="checkbox" name="auto_start" value="true" checked role="switch" />
                Auto-start
              </label>
              <label>
                <input type="checkbox" name="run_in_terminal" value="true" role="switch" />
                External Terminal
              </label>
            </fieldset>
          </details>

          <button type="submit" style="margin-top: 12px;">Save Process</button>
        </form>
      </div>

    </div>
    """
  end

  defp get_worker_state(project_name, proc_id) do
    NovaSupervisor.ProcessWorker.get_state(project_name, proc_id)
  end
end
