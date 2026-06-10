defmodule NovaSupervisor.Application do
  use Application

  @impl true
  def start(_type, _args) do
    # Temporarily stop Mnesia to allow schema creation, then start it
    :application.stop(:mnesia)
    NovaSupervisor.MnesiaStore.init()

    children = [
      {Registry, keys: :unique, name: NovaSupervisor.Registry},
      # Start the PubSub system (Required for LiveView)
      {Phoenix.PubSub, name: NovaSupervisor.PubSub},

      NovaSupervisor.BusManagerSupervisor,
      NovaSupervisor.ProcessSupervisor,
      NovaSupervisorWeb.Endpoint
    ]

    opts = [strategy: :one_for_one, name: NovaSupervisor.Supervisor]
    {:ok, pid} = Supervisor.start_link(children, opts)

    # UPDATED: Auto-start projects AND their attached processes
    Task.start(fn ->
      Process.sleep(1000) # Give Mnesia and Registry time to settle
      NovaSupervisor.ProjectSchema.all()
      |> Enum.filter(& &1.auto_start)
      |> Enum.each(fn proj ->
        # 1. Start the Manager Daemon
        NovaSupervisor.BusManagerSupervisor.start_manager(proj)

        # 2. Wait for the manager binary to boot before starting workers
        Task.start(fn ->
          Process.sleep(1500)
          processes =
            NovaSupervisor.ProcessSchema.all_for_project(proj.name)
            |> Enum.filter(& &1.auto_start)
            |> Enum.sort_by(&{&1.run_order, &1.id})

          Enum.each(processes, fn proc ->
            NovaSupervisor.ProcessSupervisor.start_worker(proc)

            # Wait up to 15 seconds for this process to report ready/idle
            # before starting the next one (75 polls x 200ms = 15s timeout)
            Enum.reduce_while(1..75, nil, fn _, _ ->
              Process.sleep(200)
              state = NovaSupervisor.BusManager.get_state(proj.name)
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
      end)
    end)

    {:ok, pid}
  end
end
