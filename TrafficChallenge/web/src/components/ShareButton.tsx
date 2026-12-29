import { useEffect, useState } from "react"
import { Check, Link2 } from "lucide-react"
import { Button } from "./ui/button"
import { Tooltip } from "./ui/tooltip"

export function ShareButton({
  section,
  params,
}: {
  section: "replays" | "playground"
  params: Record<string, string>
}) {
  const [copied, setCopied] = useState(false)
  const query = new URLSearchParams(params).toString()
  useEffect(() => {
    setCopied(false)
  }, [query])
  useEffect(() => {
    if (!copied) return
    const timer = setTimeout(() => setCopied(false), 2000)
    return () => clearTimeout(timer)
  }, [copied])
  const label = copied
    ? "Link copied"
    : section === "replays"
      ? "Copy replay link"
      : "Copy setup link"
  async function copy() {
    const url = new URL(location.href)
    url.search = query
    url.hash = section
    try {
      await navigator.clipboard.writeText(url.href)
      setCopied(true)
    } catch {
      window.prompt("Copy this link", url.href)
    }
  }
  return (
    <Tooltip content={label}>
      <Button size="icon-lg" variant="ghost" onClick={copy} aria-label={label}>
        {copied ? <Check className="text-emerald-300" /> : <Link2 className="size-[18px]" />}
      </Button>
    </Tooltip>
  )
}
