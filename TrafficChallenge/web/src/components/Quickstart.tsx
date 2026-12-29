import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "./ui/collapsible"
import { ChevronDown, Check, Copy, Download, Terminal } from "lucide-react"
import { useEffect, useState } from "react"
import type { Release } from "@/model"
import { Button, ButtonLink } from "./ui/button"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "./ui/tabs"
const commands = [
  {
    id: "run",
    name: "Run locally",
    body: "cargo run --release --locked -- gate --replay gate.replay.html",
  },
  {
    id: "judge",
    name: "Judge a planner",
    body: `rustup target add wasm32-unknown-unknown
python3 scripts/bench.py build runs/starter.wasm
python3 scripts/bench.py judge runs/starter.wasm --suite quick`,
  },
  {
    id: "blind",
    name: "Blind contest",
    body: `python3 scripts/bench.py split --blind ../agent-a ../agent-b
python3 scripts/bench.py pack ../private.json --layouts 8 --orders 2`,
  },
]
function CopyButton({ text, label = "Copy command" }: { text: string; label?: string }) {
  const [state, setState] = useState("Copy")
  useEffect(() => {
    if (state === "Copy") return
    const timer = setTimeout(() => setState("Copy"), 2200)
    return () => clearTimeout(timer)
  }, [state])
  async function copy() {
    try {
      await navigator.clipboard.writeText(text)
      setState("Copied")
    } catch {
      setState("Select text to copy")
    }
  }
  return (
    <Button
      variant="ghost"
      size="sm"
      onClick={copy}
      aria-label={label}
      className="text-muted-foreground gap-1.5 text-xs"
    >
      {state === "Copied" ? <Check /> : <Copy />}
      <span aria-live="polite">{state}</span>
    </Button>
  )
}

export function Quickstart({ release }: { release: Release }) {
  return (
    <section
      id="quickstart"
      className="grid items-start gap-8 py-12 lg:grid-cols-[.73fr_1.27fr] lg:gap-16 lg:py-16"
    >
      <div>
        <h2 className="section-title">Quickstart</h2>
        <p className="text-muted-foreground mt-3 max-w-md leading-relaxed">
          Extract the ZIP and open a terminal in the project folder. You’ll need stable Rust, Python
          3.10 or later, and Git. The first build downloads dependencies. Edit{" "}
          <code>src/solver.rs</code> to try your own planner.
        </p>
        <ButtonLink
          className="mt-6 h-11 font-semibold"
          variant="outline"
          download
          href={release.archive}
        >
          <Download />
          Download v{release.version}
        </ButtonLink>
        <Collapsible className="text-muted-foreground mt-2 text-xs">
          <CollapsibleTrigger className="group flex min-h-11 items-center gap-2 text-sm hover:text-white">
            Verify SHA-256{" "}
            <ChevronDown className="size-4 transition-transform group-data-panel-open:rotate-180" />
          </CollapsibleTrigger>
          <CollapsibleContent className="bg-muted rounded-lg border p-3">
            <code className="mt-2 block max-w-sm break-all select-all">{release.digest}</code>
            <CopyButton text={release.digest} label="Copy checksum" />
          </CollapsibleContent>
        </Collapsible>
      </div>
      <Tabs defaultValue={commands[0].id} className="min-w-0 gap-0">
        <TabsList
          variant="line"
          aria-label="Quickstart commands"
          className="max-w-full gap-0 sm:gap-4"
        >
          {commands.map((item) => (
            <TabsTrigger
              key={item.name}
              className="px-1.5 text-xs max-[375px]:px-1 max-[375px]:text-[11px] sm:px-2 sm:text-sm"
              value={item.id}
            >
              {item.name}
            </TabsTrigger>
          ))}
        </TabsList>
        {commands.map((item) => (
          <TabsContent
            className="mt-4 min-w-0 overflow-hidden rounded-xl border bg-[#12151a]"
            key={item.name}
            value={item.id}
          >
            <div className="flex items-center justify-between border-b py-1 pr-2 pl-4">
              <div className="label flex items-center gap-2">
                <Terminal className="size-4" />
                Terminal
              </div>
              <CopyButton text={item.body} />
            </div>
            <pre className="min-h-30 p-5 font-mono text-[13px] leading-relaxed wrap-anywhere whitespace-pre-wrap text-[#e5e7eb]">
              <code>{item.body}</code>
            </pre>
          </TabsContent>
        ))}
        <div className="text-muted-foreground mt-4 flex gap-6 text-sm">
          <a download href="README.md" className="hover:text-white">
            Readme ↓
          </a>
          <a download href="PROTOCOL.md" className="hover:text-white">
            Scoring protocol ↓
          </a>
        </div>
      </Tabs>
    </section>
  )
}
