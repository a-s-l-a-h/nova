defmodule NovaSupervisor.BundledTools do
  @doc """
  Returns the nova_tools directory path.
  - Burrito binary: next to the executable
  - mix phx.server: project root (same logic as nova_data)
  """
  def nova_tools_dir do
    case :init.get_argument(:burrito_erts_dir) do
      {:ok, [[dir | _]]} ->
        Path.join([dir, "..", "nova_tools"]) |> Path.expand()
      :error ->
        Path.join(File.cwd!(), "nova_tools")
    end
  end

  @doc """
  Returns the full path to the code-server binary.
  User must manually place the extracted code-server folder at:
    nova_tools/code-server/bin/code-server
  """
  def code_server_bin do
    Path.join([nova_tools_dir(), "code-server", "bin", "code-server"])
  end

  @doc """
  Resolves which code-server binary to use.
  Returns {:ok, path} or {:error, reason}
  """
  def resolve_code_server do
    bundled = code_server_bin()
    cond do
      File.exists?(bundled) ->
        {:ok, bundled}
      System.find_executable("code-server") != nil ->
        {:ok, System.find_executable("code-server")}
      true ->
        {:error, "code-server not found. Place it at: #{bundled}"}
    end
  end
end
