import Config

# 1. Provide the FULL server configuration directly in the compile-time prod config
config :nova_supervisor, NovaSupervisorWeb.Endpoint,
  server: true,
  adapter: Bandit.PhoenixAdapter,
  http: [ip: {0, 0, 0, 0}, port: 4000],
  url: [host: "localhost", port: 4000],
  secret_key_base: "Vp1Z+T7D/B7Vn3W3PzKj1R/uI7e1Z+T7D/B7Vn3W3PzKj1R/uI7e1Z+T7D/B7Vn3"

  # Note: I removed `cache_static_manifest` for now. If that file is missing
  # during the Burrito build, it will cause Phoenix to silently fail to boot!

# 2. Force Debug Logging
config :logger, level: :debug
