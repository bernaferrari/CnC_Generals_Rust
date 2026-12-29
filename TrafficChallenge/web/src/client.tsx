import { hydrateRoot } from "react-dom/client"
import { App } from "./App"
import type { Release } from "./model"

const release: Release = JSON.parse(document.getElementById("release")!.textContent!)
hydrateRoot(document.getElementById("root")!, <App release={release} />)
