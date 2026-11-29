/// Static asset descriptors, FerroUI XAML view template, and interactive browser shell
/// matching `netDxf.Shadow.Studio.Web.StudioWebAssets`.
pub struct StudioWebAssets;

impl StudioWebAssets {
    pub const APP_TITLE: &'static str = "netDxf Shadow Studio (FerroUI + Skia)";
    pub const UI_FRAMEWORK: &'static str = "FerroUI";
    pub const RENDER_BACKEND: &'static str = "Skia";
    pub const SHELL: &'static str = "studio-shell.html";
    pub const DIAGNOSTICS: &'static str = "diagnostics-shell.html";

    /// Returns the FerroUI XAML window template for hosting [`crate::FerroStudioApp`] in `FerroUI`.
    pub fn ferro_xaml() -> &'static str {
        r##"<Window xmlns="https://github.com/wieslawsoltes/FerroUI"
        Title="netDxf Shadow Studio (FerroUI + Skia)"
        Width="1440" Height="900">
  <DockPanel LastChildFill="True">
    <Border DockPanel.Dock="Top" Height="40" Background="#1E222A">
      <StackPanel Orientation="Horizontal" Spacing="8" Margin="8,4">
        <Button Name="ZoomFitButton" Content="Zoom Fit" />
        <Button Name="UndoButton" Content="Undo" />
        <Button Name="RedoButton" Content="Redo" />
        <Button Name="SaveDxfButton" Content="Export DXF" />
      </StackPanel>
    </Border>
    <Border DockPanel.Dock="Left" Width="260" Background="#1A1D24">
      <StackPanel Name="LayersAndBlocksPanel" Spacing="6" Margin="8" />
    </Border>
    <Border DockPanel.Dock="Right" Width="320" Background="#1A1D24">
      <StackPanel Name="InspectorAndAgentPanel" Spacing="6" Margin="8" />
    </Border>
    <Border Background="#181A1F">
      <Image Name="SkiaViewportSurface" Stretch="Uniform" />
    </Border>
  </DockPanel>
</Window>"##
    }

    /// Returns a self-contained HTML/JS Studio shell wired to the Studio HTTP API endpoints.
    pub fn index_html() -> &'static str {
        r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <title>netDxf Shadow Studio (FerroUI + Skia)</title>
  <style>
    body { margin: 0; font-family: system-ui, sans-serif; background: #181a1f; color: #e5e7eb; display: flex; flex-direction: column; height: 100vh; }
    header { display: flex; gap: 8px; padding: 8px 12px; background: #1e222a; border-bottom: 1px solid #2d333f; align-items: center; }
    main { flex: 1; display: grid; grid-template-columns: 240px 1fr 300px; overflow: hidden; }
    aside { padding: 10px; overflow: auto; background: #1a1d24; border-right: 1px solid #2d333f; }
    aside:last-child { border-right: none; border-left: 1px solid #2d333f; }
    #viewport { width: 100%; height: 100%; overflow: hidden; display: flex; align-items: center; justify-content: center; }
    #viewport svg { width: 100%; height: 100%; }
    button { background: #2d333f; color: #f3f4f6; border: 1px solid #3f4756; padding: 4px 10px; border-radius: 4px; cursor: pointer; }
    pre { font-size: 12px; white-space: pre-wrap; word-break: break-word; }
  </style>
</head>
<body>
  <header>
    <strong>netDxf Shadow Studio</strong>
    <button onclick="refreshAll()">Refresh</button>
    <button onclick="downloadDxf()">Export DXF</button>
    <span id="status">Loading…</span>
  </header>
  <main>
    <aside><h3>Documents &amp; Layers</h3><pre id="layers"></pre></aside>
    <div id="viewport"></div>
    <aside><h3>Studio State &amp; Agents</h3><pre id="state"></pre></aside>
  </main>
  <script>
    async function refreshAll() {
      const [docs, state, svg] = await Promise.all([
        fetch('/api/documents').then(r => r.json()),
        fetch('/api/state').then(r => r.json()),
        fetch('/api/cad/render').then(r => r.text())
      ]);
      document.getElementById('viewport').innerHTML = svg;
      document.getElementById('layers').textContent = JSON.stringify({ docs, layers: state.layers || [] }, null, 2);
      document.getElementById('state').textContent = JSON.stringify(state, null, 2);
      document.getElementById('status').textContent = 'Ready';
    }
    function downloadDxf() { window.location.href = '/api/save'; }
    refreshAll();
  </script>
</body>
</html>"##
    }
}
