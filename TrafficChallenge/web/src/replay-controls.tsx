import { useSyncExternalStore } from "react"
import { createRoot } from "react-dom/client"
import {
  Select,
  SelectContent,
  SelectTrigger,
  SelectValue,
  SelectItem,
} from "@/components/ui/select"
import { Slider } from "@/components/ui/slider"

// A downloaded recording still runs on its own without React or the site.
// When bundled with the site, enhance its controls and leave all playback
// state (including bookmarks, keyboard shortcuts and comparison) in the player.
type Control = HTMLSelectElement | HTMLInputElement
function listen(update: () => void) {
  document.addEventListener("replay:sync", update)
  return () => document.removeEventListener("replay:sync", update)
}
function Enhanced({ control }: { control: Control }) {
  const value = useSyncExternalStore(listen, () => control.value)
  const label = control.getAttribute("aria-label")!
  function change(value: string) {
    control.value = value
    control.dispatchEvent(new Event(control instanceof HTMLSelectElement ? "change" : "input"))
    document.dispatchEvent(new Event("replay:sync"))
  }
  if (control instanceof HTMLInputElement) {
    return (
      <Slider
        label={label}
        format={() => control.getAttribute("aria-valuetext") ?? value}
        max={Number(control.max)}
        value={Number(value)}
        onValueChange={(v) => change(String(v))}
      />
    )
  }
  return (
    <Select
      value={value}
      onValueChange={(v) => {
        if (v !== null) change(v)
      }}
    >
      <SelectTrigger aria-label={label} className="min-h-11 gap-2 text-[14px]">
        <SelectValue>{control.selectedOptions[0]?.text}</SelectValue>
      </SelectTrigger>
      <SelectContent className="min-w-36">
        {Array.from(control.options, (o) => (
          <SelectItem key={o.value} value={o.value} label={o.text} className="text-[14px]">
            {o.text}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}

for (const control of document.querySelectorAll<Control>("select, #seek")) {
  const mount = document.createElement("div")
  mount.className = "replay-" + control.id
  control.after(mount)
  control.hidden = true
  createRoot(mount).render(<Enhanced control={control} />)
}
