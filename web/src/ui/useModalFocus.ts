import { useEffect, type RefObject } from 'react'

const FOCUSABLE = 'button, input, a[href], select, textarea, [tabindex]:not([tabindex="-1"])'

/**
 * Focus for anything modal: focus moves in on open (to `initial`, else the
 * first field, else the first control), Escape calls `onClose`, Tab stays
 * inside, and focus goes back to what had it before.
 */
export function useModalFocus(ref: RefObject<HTMLElement | null>, onClose: () => void, initial?: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null
    const box = ref.current!
    const focusable = () => Array.from(box.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => !el.hasAttribute('disabled'))
    const first = initial?.current ?? box.querySelector<HTMLElement>('input, select, textarea') ?? focusable()[0]
    first?.focus()
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') { e.stopPropagation(); onClose(); return }
      if (e.key !== 'Tab') return
      const f = focusable()
      if (f.length === 0) return
      const i = f.indexOf(document.activeElement as HTMLElement)
      if (e.shiftKey && i <= 0) { e.preventDefault(); f[f.length - 1]!.focus() }
      else if (!e.shiftKey && i === f.length - 1) { e.preventDefault(); f[0]!.focus() }
    }
    document.addEventListener('keydown', onKey)
    return () => { document.removeEventListener('keydown', onKey); before?.focus?.() }
    // onClose is read once; a modal is remounted per use.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
}
