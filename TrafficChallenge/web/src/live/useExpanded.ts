import { useEffect, useState } from "react"

// Keep the simulation mounted and portal menus available in both display modes.
export function useExpanded() {
  const [expanded, setExpanded] = useState(false)
  useEffect(() => {
    if (!expanded) return
    const previous = document.body.style.overflow
    document.body.style.overflow = "hidden"
    const root = document.getElementById("playground")!
    const siblings: HTMLElement[] = []
    for (let node = root; node.parentElement && node !== document.body; node = node.parentElement) {
      for (const item of node.parentElement.children) {
        if (item !== node && item instanceof HTMLElement && !item.inert) {
          item.inert = true
          siblings.push(item)
        }
      }
    }
    function exit() {
      if (!document.fullscreenElement) setExpanded(false)
    }
    function escape(e: KeyboardEvent) {
      if (
        e.key === "Escape" &&
        !e.defaultPrevented &&
        !document.querySelector("[role=listbox],[role=alertdialog]")
      )
        setExpanded(false)
    }
    document.addEventListener("fullscreenchange", exit)
    window.addEventListener("keydown", escape)
    return () => {
      document.removeEventListener("fullscreenchange", exit)
      window.removeEventListener("keydown", escape)
      document.body.style.overflow = previous
      siblings.forEach((item) => (item.inert = false))
      if (document.fullscreenElement === document.documentElement)
        void document.exitFullscreen().catch(() => {})
    }
  }, [expanded])
  function toggle() {
    if (!expanded && document.fullscreenEnabled)
      void document.documentElement.requestFullscreen().catch(() => {})
    setExpanded(!expanded)
  }
  return { expanded, toggle }
}
