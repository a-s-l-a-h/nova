defmodule NovaSupervisorWeb.Router do
  use NovaSupervisorWeb, :router

  pipeline :browser do
    plug :accepts, ["html"]
    plug :fetch_session
    plug :fetch_live_flash
    plug :put_root_layout, html: {NovaSupervisorWeb.Layouts, :root}
    plug :protect_from_forgery
    plug :put_secure_browser_headers
  end

  scope "/", NovaSupervisorWeb do
    pipe_through :browser
    live "/", ProjectLive, :index
    live "/projects/:name", ProjectLive, :show
  end
end