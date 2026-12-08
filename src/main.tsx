import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { I18nProvider } from "./i18n";
import { applyThemeToDocument, readStoredTheme, resolveTheme } from "./theme";
import "./styles.css";

applyThemeToDocument(resolveTheme(readStoredTheme()));

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <I18nProvider>
      <App />
    </I18nProvider>
  </React.StrictMode>,
);
