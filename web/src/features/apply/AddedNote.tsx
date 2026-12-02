import s from './AddedNote.module.css'

/**
 * What a suggestion claims that the CV does not, so the candidate knows what
 * they will be asked about. Nothing shows when it only rephrases the CV.
 */
export function AddedNote({ added, what = 'this' }: { added: string[]; what?: string }) {
  if (added.length === 0) return null
  return (
    <p className={s.added}>
      <strong>Added to match the job:</strong> {added.join('; ')}. Be ready to back {what} up.
    </p>
  )
}
