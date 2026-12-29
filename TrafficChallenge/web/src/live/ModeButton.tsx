import { AlertDialog } from "@base-ui/react/alert-dialog"
import { Columns2, MousePointer2 } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Tooltip } from "@/components/ui/tooltip"

export function ModeButton({
  paired,
  edited,
  toggle,
}: {
  paired: boolean
  edited: boolean
  toggle: () => void
}) {
  const button = (
    <Button
      variant="outline"
      className="data-active:border-primary/50 data-active:bg-primary/10 data-active:text-primary min-w-11 gap-1.5 px-2.5 text-xs max-[355px]:px-1.5 sm:px-3 sm:text-sm"
      data-active={paired || undefined}
      onClick={edited ? undefined : toggle}
    >
      {paired ? (
        <MousePointer2 className="max-[400px]:hidden" />
      ) : (
        <Columns2 className="max-[400px]:hidden" />
      )}
      {paired ? "Solo" : "Compare"}
    </Button>
  )
  if (!edited)
    return (
      <Tooltip
        content={paired ? "Start a new solo run" : "Restart both planners with the original orders"}
      >
        {button}
      </Tooltip>
    )
  return (
    <AlertDialog.Root>
      <AlertDialog.Trigger render={button} />
      <AlertDialog.Portal>
        <AlertDialog.Backdrop className="fixed inset-0 z-50 bg-black/70" />
        <AlertDialog.Popup className="bg-popover fixed top-1/2 left-1/2 z-50 w-[min(26rem,92vw)] -translate-x-1/2 -translate-y-1/2 rounded-2xl border border-white/15 p-5 shadow-2xl">
          <AlertDialog.Title className="text-lg font-semibold tracking-tight">
            Start a comparison?
          </AlertDialog.Title>
          <AlertDialog.Description className="text-muted-foreground mt-2 text-sm leading-relaxed">
            Both planners will start with the original orders. Your squad commands and reverse
            settings will be cleared.
          </AlertDialog.Description>
          <div className="mt-5 flex justify-end gap-2">
            <AlertDialog.Close render={<Button variant="outline" />}>Keep run</AlertDialog.Close>
            <AlertDialog.Close render={<Button onClick={toggle} />}>Compare</AlertDialog.Close>
          </div>
        </AlertDialog.Popup>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  )
}
