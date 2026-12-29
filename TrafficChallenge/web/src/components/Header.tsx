import { Badge } from "./ui/badge"
import { Menu, X, ArrowUpRight } from "lucide-react"
import { useState, useEffect, useRef } from "react"
import { Button, ButtonLink } from "./ui/button"
import { cn } from "@/lib/utils"

const sections = ["Overview", "Playground", "Leaderboard", "Replays", "Quickstart"]
const repository = "https://github.com/bernaferrari/CnC_Generals_Rust/tree/main/TrafficChallenge"

export function Brand() {
  return (
    <a
      href="#overview"
      className="inline-flex min-h-11 items-center gap-2.5 text-[19px] leading-none font-bold tracking-[-.05em] whitespace-nowrap max-[365px]:gap-2 max-[365px]:text-base"
    >
      <img src="./mark.svg" className="w-9 max-[365px]:w-7" width="36" height="27" alt="" />
      Traffic Challenge
    </a>
  )
}

function SourceLink({ className }: { className?: string }) {
  return (
    <ButtonLink
      variant="outline"
      className={cn("h-11 max-sm:size-11 max-sm:px-0", className)}
      href={repository}
      aria-label="Source on GitHub"
    >
      <svg className="size-[18px]" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
        <path d="M12 .5a12 12 0 0 0-3.8 23.38c.6.11.82-.26.82-.58v-2.2c-3.35.72-4.05-1.43-4.05-1.43-.54-1.4-1.34-1.76-1.34-1.76-1.09-.74.09-.73.09-.73 1.2.08 1.84 1.24 1.84 1.24 1.07 1.84 2.81 1.31 3.5 1 .1-.78.42-1.31.76-1.61-2.67-.3-5.47-1.34-5.47-5.94 0-1.31.47-2.39 1.24-3.23-.13-.3-.54-1.53.12-3.19 0 0 1.01-.32 3.3 1.23a11.4 11.4 0 0 1 6 0c2.3-1.55 3.3-1.23 3.3-1.23.66 1.66.25 2.89.13 3.19.77.84 1.23 1.92 1.23 3.23 0 4.61-2.81 5.63-5.48 5.93.43.37.82 1.11.82 2.23v3.27c0 .32.21.69.83.58A12 12 0 0 0 12 .5" />
      </svg>
      <span className="max-sm:hidden">GitHub</span>
      <ArrowUpRight className="text-muted-foreground max-sm:hidden" />
    </ButtonLink>
  )
}

export function Header({ version }: { version: string }) {
  const header = useRef<HTMLElement>(null)
  const menu = useRef<HTMLButtonElement>(null)
  const [opened, setOpened] = useState(false)
  useEffect(() => {
    if (!opened) return
    const desktop = matchMedia("(min-width: 64rem)")
    const close = () => setOpened(false)
    function outside(event: Event) {
      if (event.target instanceof Node && !header.current?.contains(event.target)) close()
    }
    function escape(event: KeyboardEvent) {
      if (event.key === "Escape" && !event.defaultPrevented) {
        close()
        menu.current?.focus()
      }
    }
    desktop.addEventListener("change", close)
    document.addEventListener("keydown", escape)
    document.addEventListener("pointerdown", outside)
    document.addEventListener("focusin", outside)
    return () => {
      desktop.removeEventListener("change", close)
      document.removeEventListener("keydown", escape)
      document.removeEventListener("pointerdown", outside)
      document.removeEventListener("focusin", outside)
    }
  }, [opened])
  const [active, setActive] = useState("overview")
  useEffect(() => {
    function update() {
      if (window.scrollY + window.innerHeight >= document.documentElement.scrollHeight - 2) {
        setActive("quickstart")
        return
      }
      const current = sections.filter(
        (item) =>
          (document.getElementById(item.toLowerCase())?.getBoundingClientRect().top ?? Infinity) <
          120,
      )
      setActive(current.at(-1)?.toLowerCase() ?? "overview")
    }
    update()
    window.addEventListener("scroll", update, { passive: true })
    window.addEventListener("resize", update)
    const observer = new ResizeObserver(update)
    observer.observe(document.body)
    return () => {
      window.removeEventListener("scroll", update)
      window.removeEventListener("resize", update)
      observer.disconnect()
    }
  }, [])
  return (
    <header className="sticky top-0 z-10 border-b bg-[#0b0d10]" ref={header}>
      <div className="wrap-site flex h-[68px] items-center justify-between gap-2 md:h-[76px] lg:gap-4">
        <div className="flex items-center gap-3" onClick={() => setOpened(false)}>
          <Brand />
          <Badge className="font-mono text-[11px] max-[410px]:hidden">v{version}</Badge>
        </div>

        <div className="flex items-center gap-1 lg:hidden">
          <SourceLink />
          <Button
            variant="ghost"
            size="icon-lg"
            ref={menu}
            aria-expanded={opened}
            aria-label={opened ? "Close navigation" : "Open navigation"}
            aria-controls="main-nav"
            onClick={() => setOpened(!opened)}
          >
            {opened ? <X className="size-5" /> : <Menu className="size-5" />}
          </Button>
        </div>
        <nav
          id="main-nav"
          aria-label="Main"
          className={cn(
            "text-sm font-medium lg:flex lg:h-full lg:gap-5 xl:gap-9",
            opened
              ? "max-lg:bg-background max-lg:absolute max-lg:inset-x-0 max-lg:top-full max-lg:grid max-lg:max-h-[calc(100dvh-78px)] max-lg:overflow-auto max-lg:overscroll-contain max-lg:border-y max-lg:px-5 max-lg:py-3 max-lg:shadow-xl"
              : "max-lg:hidden",
          )}
        >
          {sections.map((name) => {
            const id = name.toLowerCase()
            return (
              <a
                key={id}
                href={"#" + id}
                onClick={() => setOpened(false)}
                aria-current={active === id ? "location" : undefined}
                className="text-muted-foreground aria-[current=location]:text-primary lg:aria-[current=location]:border-primary max-lg:aria-[current=location]:bg-muted flex min-h-11 items-center border-transparent transition-colors hover:text-white max-lg:rounded-lg max-lg:px-3 lg:border-b-2 lg:pt-0.5 lg:aria-[current=location]:text-white"
              >
                {name}
              </a>
            )
          })}
        </nav>
        <SourceLink className="max-lg:hidden" />
      </div>
    </header>
  )
}
