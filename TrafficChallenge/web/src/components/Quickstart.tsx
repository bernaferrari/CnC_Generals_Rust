import { ArrowDownToLine, Check, ChevronDown, Copy, Download, Terminal } from "lucide-react"
import { useEffect, useState } from "react"
import type { Release } from "@/model"
import { Button, ButtonLink } from "./ui/button"
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "./ui/collapsible"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "./ui/tabs"

const commands = [
  {
    id: "run",
    name: "Run locally",
    title: "Single gate",
    body: `mkdir -p runs
cargo run --release --locked -- gate --replay runs/gate.replay.html`,
    help: (
      <>
        Open <code>runs/gate.replay.html</code> in your browser. Select a unit to trace its route
        through the gate.
      </>
    ),
  },
  {
    id: "judge",
    name: "Judge",
    title: "Quick suite",
    body: `rustup target add wasm32-unknown-unknown
python3 scripts/bench.py build runs/starter.wasm
python3 scripts/bench.py judge runs/starter.wasm --suite quick`,
    help: (
      <>
        Open <code>runs/results.html</code> to see scores and timing for six courses. Edit{" "}
        <code>src/solver.rs</code>, then repeat the build and judge commands.
      </>
    ),
  },
  {
    id: "blind",
    name: "Blind contest",
    title: "Contest setup",
    body: `python3 scripts/bench.py split --blind ../agent-a ../agent-b
python3 scripts/bench.py pack ../private.json --layouts 8 --orders 2`,
    help: (
      <>
        Use fresh paths. Give each contestant one isolated copy of <code>agent-a</code> or{" "}
        <code>agent-b</code>. Keep <code>private.json</code> with the judge. The README explains how
        to score submissions.
      </>
    ),
  },
]

function CopyButton({ text, target, label }: { text: string; target: string; label: string }) {
  const [state, setState] = useState("Copy")
  useEffect(() => {
    if (state === "Copy") return
    const timer = setTimeout(() => setState("Copy"), 2400)
    return () => clearTimeout(timer)
  }, [state])
  async function copy() {
    try {
      await navigator.clipboard.writeText(text)
      setState("Copied")
    } catch {
      const code = document.getElementById(target)
      if (code) window.getSelection()?.selectAllChildren(code)
      setState("Copy manually")
    }
  }
  return (
    <Button
      variant="ghost"
      onClick={copy}
      aria-label={label}
      className="text-muted-foreground gap-1.5 px-2.5 text-xs"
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
      aria-labelledby="quickstart-title"
      className="grid grid-cols-1 items-start gap-6 py-12 lg:grid-cols-[.73fr_1.27fr] lg:gap-16 lg:py-16"
    >
      <div className="min-w-0">
        <h2 id="quickstart-title" className="section-title">
          Quickstart
        </h2>
        <p className="text-muted-foreground mt-3 max-w-lg leading-relaxed">
          Extract the ZIP and open a terminal in the <code>TrafficChallenge</code> folder. Use
          stable Rust via rustup, Python 3.10 or later, and Git. The first build downloads
          dependencies.
        </p>
        <ButtonLink
          className="mt-5 font-semibold"
          variant="outline"
          download
          href={release.archive}
        >
          <Download />
          Download v{release.version}
        </ButtonLink>
        <Collapsible className="text-muted-foreground mt-1 text-xs">
          <CollapsibleTrigger className="group flex min-h-11 items-center gap-2 text-sm hover:text-white">
            SHA-256 checksum
            <ChevronDown className="size-4 transition-transform group-data-panel-open:rotate-180" />
          </CollapsibleTrigger>
          <CollapsibleContent className="bg-muted rounded-lg border px-4 pt-3 pb-1">
            Compare the ZIP’s SHA-256 hash with this value.
            <code id="archive-digest" className="text-foreground mt-2 block break-all select-all">
              {release.digest}
            </code>
            <div className="mt-1 -ml-2.5">
              <CopyButton text={release.digest} target="archive-digest" label="Copy checksum" />
            </div>
          </CollapsibleContent>
        </Collapsible>
      </div>
      <Tabs defaultValue={commands[0].id} className="min-w-0 gap-0">
        <TabsList
          variant="line"
          aria-label="Quickstart commands"
          className="w-full justify-between gap-0 sm:justify-start sm:gap-4"
        >
          {commands.map((item) => (
            <TabsTrigger key={item.id} className="px-2 text-[13px] sm:text-sm" value={item.id}>
              {item.name}
            </TabsTrigger>
          ))}
        </TabsList>
        {commands.map((item) => (
          <TabsContent className="mt-4" key={item.id} value={item.id}>
            <div className="overflow-hidden rounded-xl border bg-[#12151a]">
              <div className="flex flex-wrap items-center justify-between gap-x-1 border-b py-1 pr-1 pl-4">
                <div className="label flex items-center gap-2 max-sm:text-[11px]">
                  <Terminal className="size-4" />
                  {item.title}
                </div>
                <CopyButton
                  text={item.body}
                  target={item.id + "-code"}
                  label={"Copy " + item.title.toLowerCase() + " commands"}
                />
              </div>
              <pre className="p-4 font-mono text-[13px] leading-relaxed wrap-anywhere whitespace-pre-wrap text-[#e5e7eb] sm:min-h-32 sm:p-5">
                <code id={item.id + "-code"}>{item.body}</code>
              </pre>
            </div>
            <p className="text-muted-foreground [&_code]:text-foreground mt-4 text-sm leading-relaxed wrap-anywhere [&_code]:text-[13px]">
              {item.help}
            </p>
          </TabsContent>
        ))}
        <div className="text-muted-foreground mt-1 flex flex-wrap gap-x-6 text-sm">
          <a
            download
            href="README.md"
            className="inline-flex min-h-11 items-center gap-1.5 hover:text-white"
          >
            <ArrowDownToLine className="size-4" /> README
          </a>
          <a
            download
            href="PROTOCOL.md"
            className="inline-flex min-h-11 items-center gap-1.5 hover:text-white"
          >
            <ArrowDownToLine className="size-4" /> Scoring protocol
          </a>
        </div>
      </Tabs>
    </section>
  )
}
