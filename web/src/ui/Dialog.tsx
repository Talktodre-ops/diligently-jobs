import { useId, useRef, type ReactNode } from 'react'
import s from './Dialog.module.css'
import { useModalFocus } from './useModalFocus'

type Props = { title: string; role?: 'dialog' | 'alertdialog'; onClose: () => void; children: ReactNode }

/**
 * A modal sheet. Focus moves in on open, Escape closes, Tab stays inside, and
 * focus returns to what opened it.
 */
export function Dialog({ title, role = 'dialog', onClose, children }: Props) {
  const ref = useRef<HTMLDivElement>(null)
  const titleId = useId()

  useModalFocus(ref, onClose)

  return (
    <div className={s.scrim} onMouseDown={(e) => { if (e.target === e.currentTarget) onClose() }}>
      <div ref={ref} className={s.sheet} role={role} aria-modal="true" aria-labelledby={titleId}>
        <h2 id={titleId} className={s.title}>{title}</h2>
        {children}
      </div>
    </div>
  )
}
