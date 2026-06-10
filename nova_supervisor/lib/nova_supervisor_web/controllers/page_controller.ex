defmodule NovaSupervisorWeb.PageController do
  use NovaSupervisorWeb, :controller

  def home(conn, _params) do
    render(conn, :home)
  end
end
