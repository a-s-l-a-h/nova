import Config

# 1. Print a message so we KNOW this file is actually running inside Burrito
IO.puts("🚀 BOOTING NOVA SUPERVISOR RUNTIME...")

# 2. Database config
config :mnesia, dir: ~c"nova_data"

# 3. ABSOLUTE OVERRIDE: Force Phoenix to run the web server no matter what
config :phoenix, serve_endpoints: true

# 4. Configure the Web Server explicitly
config :nova_supervisor, NovaSupervisorWeb.Endpoint,
  server: true,
  adapter: Bandit.PhoenixAdapter,
  http: [ip: {0, 0, 0, 0}, port: 4000],
  url: [host: "localhost", port: 4000],
  secret_key_base: "Vp1Z+T7D/B7Vn3W3PzKj1R/uI7e1Z+T7D/B7Vn3W3PzKj1R/uI7e1Z+T7D/B7Vn3"
