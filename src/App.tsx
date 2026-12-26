import { useState } from "react";
import { TitleBar } from "./components/TitleBar";
import { Sidebar, type PageId } from "./components/Sidebar";
import { Home } from "./pages/Home";
import { Vpn } from "./pages/Vpn";
import { GameModePage } from "./pages/GameModePage";
import { Monitoring } from "./pages/Monitoring";
import { Benchmark } from "./pages/Benchmark";
import { GameSettings } from "./pages/GameSettings";
import { WinSettings } from "./pages/WinSettings";
import { Drivers } from "./pages/Drivers";
import { Devices } from "./pages/Devices";

export default function App() {
  const [page, setPage] = useState<PageId>("home");

  let content;
  if (page === "home") content = <Home onNavigate={setPage} />;
  else if (page === "vpn") content = <Vpn />;
  else if (page === "processes") content = <GameModePage />;
  else if (page === "monitoring") content = <Monitoring />;
  else if (page === "fps") content = <Benchmark onNavigate={setPage} />;
  else if (page === "games") content = <GameSettings onNavigate={setPage} />;
  else if (page === "settings") content = <WinSettings />;
  else if (page === "drivers") content = <Drivers />;
  else content = <Devices />;

  return (
    <div className="app">
      <TitleBar />
      <div className="body">
        <Sidebar page={page} onNavigate={setPage} />
        {content}
      </div>
    </div>
  );
}
