import React from "react";
import ReactDOM from "react-dom/client";
import { TrayPopup } from "./pages/TrayPopup";
import "./styles/global.css";
import { initLang } from "./i18n";

initLang().then(() => {
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <TrayPopup />
    </React.StrictMode>,
  );
});
