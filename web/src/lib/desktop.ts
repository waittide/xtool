/**
 * Thin Tauri v2 desktop IPC bridge.
 * Only handles native OS interactions unavailable in standard browsers (file/folder picker).
 * All business APIs go through the unified local/remote Axum HTTP gateway.
 */

interface TauriInternals {
  invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>
}

function getTauri(): TauriInternals | null {
  const w = window as unknown as { __TAURI_INTERNALS__?: TauriInternals }
  return w.__TAURI_INTERNALS__ ?? null
}

export function isTauriDesktop(): boolean {
  return getTauri() !== null
}

export async function pickLocalFile(extensions: string[]): Promise<string | null> {
  const tauri = getTauri()
  if (!tauri) return null
  return tauri.invoke<string | null>('pick_local_file', { extensions })
}

export async function pickLocalFolder(): Promise<string | null> {
  const tauri = getTauri()
  if (!tauri) return null
  return tauri.invoke<string | null>('pick_local_folder')
}
