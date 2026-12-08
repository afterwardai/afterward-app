import React from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles.css";
import { Popover } from "./Popover";

// The menu bar's window loads the same page; the shell marks it. `#/popover` shows it in a plain browser.
const popover = "__AFTERWARD_POPOVER__" in window || window.location.hash === "#/popover";
createRoot(document.getElementById("root")!).render(<React.StrictMode>{popover ? <Popover /> : <App />}</React.StrictMode>);
