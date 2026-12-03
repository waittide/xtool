<script setup lang="ts">
import {
  AlignHorizontalJustifyCenter,
  AlignVerticalJustifyCenter,
  Captions,
  Clock,
  Cloud,
  Cpu,
  Crop,
  Crosshair,
  FileAudio,
  FileText,
  FolderKanban,
  FolderOpen,
  Languages,
  Maximize,
  Merge,
  Minimize,
  Move,
  PanelRightClose,
  PanelRightOpen,
  Pause,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  ScanText,
  Scissors,
  Search,
  SkipBack,
  SkipForward,
  Square,
  Subtitles,
  Trash2,
  Upload,
  Users,
  Volume2,
  VolumeX,
} from 'lucide-vue-next'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import SubtitleExportBar from '@/components/SubtitleExportBar.vue'
import {
  Badge,
  Button,
  Card,
  ConfirmDialog,
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
  Dialog,
  Input,
  Label,
  Progress,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Separator,
  Slider,
  Switch,
  Tabs,
  TabsList,
  TabsTrigger,
} from '@/components/ui'
import { api, formatTimeMs, parseTimeInputMs, sseHub } from '@/lib/api'
import { isTauriDesktop, pickLocalFile } from '@/lib/desktop'
import { useSystemStore } from '@/stores/system'
import type {
  AsrBackendKind,
  EmbeddedSubtitleTrack,
  OcrBackendKind,
  OcrMode,
  OcrParams,
  SubtitleOverlayMode,
  SubtitleProject,
  SubtitleProjectSummary,
  SubtitleWriteTarget,
  TranscribeParams,
  TranscriptSegment,
} from '@/types/api'

const store = useSystemStore()
const router = useRouter()
const { t } = useI18n()

// ---- Projects & Shell ----
const projects = ref<SubtitleProjectSummary[]>([])
const selectedId = ref<string | null>(null)
const current = ref<SubtitleProject | null>(null)
const uploading = ref(false)
const uploadProgress = ref(0)
const dragCounter = ref(0)
const isDraggingFile = computed(() => dragCounter.value > 0)
const extractingTrack = ref<number | null>(null)
const dirty = ref(false)
const saving = ref(false)
const uploadInputRef = ref<HTMLInputElement | null>(null)
const showProjectsDialog = ref(false)
const pendingDeleteProject = ref<SubtitleProjectSummary | null>(null)
const deletingProject = ref(false)
const pendingSwitchProjectId = ref<string | null>(null)

// ---- Layout (Plan A: Top Video + Right Inspector / Bottom Full-Width Table) ----
const workspaceRef = ref<HTMLElement | null>(null)
const topHeightPct = ref(46)
const resizingSplit = ref(false)
const showInspector = ref(true)
const inspectorTab = ref<'asr' | 'ocr' | 'speakers'>('asr')

// ---- Custom Non-Obstructing Media Player ----
const playerContainerRef = ref<HTMLElement | null>(null)
const videoStageRef = ref<HTMLElement | null>(null)
const videoFrameRef = ref<HTMLElement | null>(null)
const mediaEl = ref<HTMLMediaElement | null>(null)
const stageSize = ref({ w: 0, h: 0 })
const videoNatural = ref({ w: 16, h: 9 })
const isPlaying = ref(false)
const isFullscreen = ref(false)
const currentTimeMs = ref(0)
const durationMs = ref(0)
const volume = ref(1)
const muted = ref(false)
const playbackRate = ref('1')
const isScrubbing = ref(false)

const fittedVideoStyle = computed(() => {
  const sw = Math.max(0, stageSize.value.w - 16)
  const sh = Math.max(0, stageSize.value.h - 16)
  if (sw === 0 || sh === 0) return { width: '100%', height: '100%' }
  const ratio = videoNatural.value.w / Math.max(1, videoNatural.value.h)
  if (sw / sh > ratio) {
    return { width: `${Math.floor(sh * ratio)}px`, height: `${Math.floor(sh)}px` }
  }
  return { width: `${Math.floor(sw)}px`, height: `${Math.floor(sw / ratio)}px` }
})

let stageObserver: ResizeObserver | null = null

// ---- Draggable Subtitle Overlay on Video (Persisted in UiPreferences) ----
const overlayMode = ref<SubtitleOverlayMode>(store.preferences.subtitle_overlay_mode || 'bilingual')
const subPos = ref({
  x: store.preferences.subtitle_overlay_x ?? 0.5,
  y: store.preferences.subtitle_overlay_y ?? 0.88,
})
const draggingSub = ref<{
  offsetX: number
  offsetY: number
} | null>(null)

const subPosMoved = computed(
  () => Math.abs(subPos.value.x - 0.5) > 0.01 || Math.abs(subPos.value.y - 0.88) > 0.01,
)

// ---- Interactive Hardsub ROI Crop Box ----
const roiEditMode = ref(false)
const draggingRoi = ref<{ startX: number; startY: number } | null>(null)

// ---- Subtitle Table Controls ----
const cueSearch = ref('')
const showTranslationCol = ref(false)
const followPlayback = ref(true)
const cueListRef = ref<HTMLElement | null>(null)
const editingCueId = ref<number | null>(null)
const showShiftDialog = ref(false)
const shiftMsInput = ref('0')

// ---- ASR Form ----
const params = ref<TranscribeParams>({
  backend: 'local',
  asr_provider: '',
  local_model: 'sense-voice',
  language: 'auto',
  enable_diarize: false,
  max_speakers: null,
  enable_vad: true,
  use_gpu: true,
  prompt: '',
})

// ---- OCR Form ----
const ocrParams = ref<OcrParams>({
  mode: 'hardsub',
  backend: 'local',
  stream_index: null,
  local_model: 'ocr-chinese',
  llm_provider: '',
  language: 'auto',
  target: 'source',
  fps: 2,
  roi: { x: 0.05, y: 0.72, width: 0.9, height: 0.25 },
  concurrency: 4,
})

// ---- Send to Translate Dialog ----
const showSendDialog = ref(false)
const sendTargetLang = ref('zh-Hans')
const sendProvider = ref('')

// ---- Derived Lists ----
const asrProviderNames = computed(() => Object.keys(store.asrProviders))
const llmProviderNames = computed(() => Object.keys(store.llmProviders))
const ocrLlmProviderNames = computed(() =>
  store.visionLlmNames.length > 0 ? store.visionLlmNames : llmProviderNames.value,
)
const localAsrModels = computed(() => store.models.filter((m) => m.category === 'asr'))
const localOcrModels = computed(() =>
  store.models.filter((m) => m.category === 'ocr' && m.role === 'rec'),
)
const desktopCapable = computed(() => isTauriDesktop() && !!store.info?.capabilities.desktop_native_fs)

const embeddedTracks = computed(() => current.value?.media?.subtitle_tracks ?? [])
const bitmapTracks = computed(() => embeddedTracks.value.filter((t) => t.kind === 'bitmap'))

const isRunning = computed(
  () => current.value?.status === 'preparing' || current.value?.status === 'transcribing',
)

const activeSegment = computed(() => {
  if (!current.value) return null
  const t = currentTimeMs.value
  return current.value.segments.find((s) => t >= s.start_ms && t <= s.end_ms) ?? null
})

const filteredSegments = computed(() => {
  if (!current.value) return []
  const q = cueSearch.value.trim().toLowerCase()
  const list = current.value.segments.map((seg, idx) => ({ seg, idx }))
  if (!q) return list
  return list.filter(
    ({ seg }) =>
      seg.text.toLowerCase().includes(q) ||
      (seg.translation?.toLowerCase().includes(q) ?? false),
  )
})

const showRoiOverlay = computed(
  () =>
    showInspector.value &&
    inspectorTab.value === 'ocr' &&
    ocrParams.value.mode === 'hardsub' &&
    !!current.value?.media?.has_video,
)

const effectiveDurationMs = computed(
  () => durationMs.value || current.value?.media?.duration_ms || 0,
)

const speakerNameMap = computed(() => {
  const map: Record<string, string> = {}
  for (const sp of current.value?.speakers ?? []) {
    map[sp.id] = sp.name
  }
  return map
})

const speakerColorMap = computed(() => {
  const map: Record<string, string> = {}
  for (const sp of current.value?.speakers ?? []) {
    map[sp.id] = sp.color
  }
  return map
})

function speakerSegmentCount(speakerId: string): number {
  return current.value?.segments.filter((s) => s.speaker_id === speakerId).length ?? 0
}

function ocrModelLabel(id: string): string {
  const key = `ocrModels.${id}`
  const translated = t(key)
  return translated === key ? id : translated
}

const asrLanguages = computed(() => [
  { value: 'auto', label: t('subtitle.autoDetect') },
  { value: 'zh', label: '中文' },
  { value: 'en', label: 'English' },
  { value: 'ja', label: '日本語' },
  { value: 'ko', label: '한국어' },
  { value: 'fr', label: 'Français' },
  { value: 'de', label: 'Deutsch' },
  { value: 'es', label: 'Español' },
  { value: 'ru', label: 'Русский' },
])

const playbackRates = ['0.75', '1', '1.25', '1.5', '2']

let unsubSse: (() => void) | null = null
let unsubSseStatus: (() => void) | null = null

async function loadProjects() {
  projects.value = await api.listSubtitleProjects()
  if (!selectedId.value && projects.value.length > 0) {
    selectedId.value = projects.value[0].id
  }
}

async function loadCurrent() {
  if (!selectedId.value) {
    current.value = null
    return
  }
  current.value = await api.getSubtitleProject(selectedId.value)
  dirty.value = false
  isPlaying.value = false
  currentTimeMs.value = 0
  durationMs.value = current.value.media?.duration_ms ?? 0

  const hasAnyTranslation = current.value.segments.some(
    (s) => !!s.translation && s.translation.trim().length > 0,
  )
  showTranslationCol.value = hasAnyTranslation

  if (current.value.last_params) {
    params.value = { ...params.value, ...current.value.last_params }
  }
  if (!params.value.asr_provider && asrProviderNames.value.length > 0) {
    params.value.asr_provider = store.preferences.default_asr_provider || asrProviderNames.value[0]
  }
  if (!localAsrModels.value.some((m) => m.id === params.value.local_model)) {
    params.value.local_model = localAsrModels.value[0]?.id ?? 'sense-voice'
  }
  if (!ocrParams.value.llm_provider && ocrLlmProviderNames.value.length > 0) {
    ocrParams.value.llm_provider =
      store.preferences.default_remote_ocr_provider || ocrLlmProviderNames.value[0]
  }
  if (bitmapTracks.value.length > 0) {
    if (!bitmapTracks.value.some((t) => t.stream_index === ocrParams.value.stream_index)) {
      ocrParams.value.stream_index = bitmapTracks.value[0].stream_index
    }
  } else {
    ocrParams.value.stream_index = null
    if (ocrParams.value.mode === 'bitmap_track') {
      ocrParams.value.mode = 'hardsub'
    }
  }
}

function onBeforeUnload(e: BeforeUnloadEvent) {
  if (!dirty.value) return
  e.preventDefault()
  e.returnValue = ''
}

function onFullscreenChange() {
  isFullscreen.value = document.fullscreenElement === playerContainerRef.value
}

function onKeyDown(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 's') {
    if (dirty.value && current.value && !saving.value) {
      e.preventDefault()
      void saveEdits()
    }
    return
  }
  if (e.key === 'Escape' && editingCueId.value != null) {
    editingCueId.value = null
    return
  }
  const tag = (e.target as HTMLElement | null)?.tagName
  if (tag === 'INPUT' || tag === 'TEXTAREA' || (e.target as HTMLElement | null)?.isContentEditable) {
    return
  }
  if (!mediaEl.value) return
  if (e.code === 'Space') {
    e.preventDefault()
    togglePlay()
  } else if (e.code === 'ArrowLeft') {
    e.preventDefault()
    nudgeTime(-2000)
  } else if (e.code === 'ArrowRight') {
    e.preventDefault()
    nudgeTime(2000)
  }
}

onMounted(async () => {
  overlayMode.value = store.preferences.subtitle_overlay_mode || 'bilingual'
  subPos.value = {
    x: store.preferences.subtitle_overlay_x ?? 0.5,
    y: store.preferences.subtitle_overlay_y ?? 0.88,
  }
  params.value.backend = store.localAsrEnabled ? 'local' : 'cloud'
  params.value.asr_provider = store.preferences.default_asr_provider || asrProviderNames.value[0] || ''
  params.value.local_model = store.preferences.default_local_asr_model || 'sense-voice'
  ocrParams.value.backend = store.localOcrEnabled ? 'local' : 'remote'
  ocrParams.value.local_model = store.preferences.default_local_ocr_model || 'ocr-chinese'
  ocrParams.value.llm_provider =
    store.preferences.default_remote_ocr_provider || ocrLlmProviderNames.value[0] || ''
  sendProvider.value = store.preferences.default_llm_provider || llmProviderNames.value[0] || ''

  document.addEventListener('fullscreenchange', onFullscreenChange)
  window.addEventListener('keydown', onKeyDown)
  window.addEventListener('beforeunload', onBeforeUnload)

  await loadProjects()
  await loadCurrent()

  unsubSseStatus = sseHub.onStatus((connected, reconnected) => {
    if (connected && reconnected) {
      void loadProjects()
      if (current.value) void loadCurrent()
    }
  })

  unsubSse = sseHub.subscribe((ev) => {
    if (ev.topic !== 'subtitle') return
    const pid = String(ev.payload.project_id ?? '')
    if (!pid) return

    if (ev.kind === 'progress') {
      const nextStatus = ev.payload.status as SubtitleProject['status'] | undefined
      if (current.value && current.value.id === pid) {
        if (nextStatus) current.value.status = nextStatus
        current.value.progress = Number(ev.payload.progress ?? current.value.progress)
        current.value.stage_label = String(ev.payload.stage_label ?? '')
        if (ev.payload.error_message) {
          current.value.error_message = String(ev.payload.error_message)
        }
      }
      if (nextStatus === 'completed' || nextStatus === 'failed' || nextStatus === 'cancelled') {
        void loadProjects()
        if (current.value && current.value.id === pid) {
          void loadCurrent()
        }
      }
    } else if (ev.kind === 'segment' && current.value && current.value.id === pid) {
      const seg = ev.payload.segment as TranscriptSegment
      if (seg) {
        const idx = current.value.segments.findIndex((s) => s.id === seg.id)
        if (idx >= 0) current.value.segments[idx] = seg
        else current.value.segments.push(seg)
      }
    } else if (ev.kind === 'completed') {
      void loadProjects()
      if (current.value && current.value.id === pid) {
        void loadCurrent()
      }
    }
  })
})

onUnmounted(() => {
  unsubSse?.()
  unsubSseStatus?.()
  stageObserver?.disconnect()
  document.removeEventListener('fullscreenchange', onFullscreenChange)
  window.removeEventListener('keydown', onKeyDown)
  window.removeEventListener('beforeunload', onBeforeUnload)
})

watch(videoStageRef, (el) => {
  stageObserver?.disconnect()
  if (!el) return
  const update = () => {
    stageSize.value = { w: el.clientWidth, h: el.clientHeight }
  }
  update()
  stageObserver = new ResizeObserver(update)
  stageObserver.observe(el)
})

watch(selectedId, () => {
  editingCueId.value = null
  void loadCurrent()
})

watch(
  () => activeSegment.value?.id,
  (id) => {
    if (!followPlayback.value || !id || !cueListRef.value) return
    const row = cueListRef.value.querySelector(`[data-cue-id="${id}"]`) as HTMLElement | null
    row?.scrollIntoView({ block: 'nearest', behavior: 'smooth' })
  },
)

// ---- Player Controls ----
function togglePlay() {
  if (!mediaEl.value) return
  if (mediaEl.value.paused) {
    void mediaEl.value.play()
  } else {
    mediaEl.value.pause()
  }
}

function nudgeTime(deltaMs: number) {
  if (!mediaEl.value) return
  const nextSec = Math.max(0, mediaEl.value.currentTime + deltaMs / 1000)
  const maxSec = effectiveDurationMs.value > 0 ? effectiveDurationMs.value / 1000 : Infinity
  mediaEl.value.currentTime = Math.min(maxSec, nextSec)
  currentTimeMs.value = Math.round(mediaEl.value.currentTime * 1000)
}

function onLoadedMetadata() {
  if (!mediaEl.value) return
  if (mediaEl.value instanceof HTMLVideoElement && mediaEl.value.videoWidth > 0 && mediaEl.value.videoHeight > 0) {
    videoNatural.value = { w: mediaEl.value.videoWidth, h: mediaEl.value.videoHeight }
  }
  if (Number.isFinite(mediaEl.value.duration) && mediaEl.value.duration > 0) {
    durationMs.value = Math.round(mediaEl.value.duration * 1000)
  }
  mediaEl.value.volume = volume.value
  mediaEl.value.muted = muted.value
  mediaEl.value.playbackRate = Number(playbackRate.value) || 1
}

function onTimeUpdate() {
  if (!mediaEl.value || isScrubbing.value) return
  currentTimeMs.value = Math.round(mediaEl.value.currentTime * 1000)
}

function onScrubUpdate(ms: number) {
  isScrubbing.value = true
  currentTimeMs.value = ms
  if (mediaEl.value) {
    mediaEl.value.currentTime = ms / 1000
  }
}

function onScrubCommit(ms: number) {
  if (mediaEl.value) {
    mediaEl.value.currentTime = ms / 1000
  }
  currentTimeMs.value = ms
  isScrubbing.value = false
}

function onVolumeChange(v: number) {
  volume.value = v
  if (v > 0 && muted.value) muted.value = false
  if (mediaEl.value) {
    mediaEl.value.volume = v
    mediaEl.value.muted = muted.value
  }
}

function toggleMute() {
  muted.value = !muted.value
  if (mediaEl.value) mediaEl.value.muted = muted.value
}

function setRate(rate: string) {
  playbackRate.value = rate
  if (mediaEl.value) mediaEl.value.playbackRate = Number(rate) || 1
}

async function toggleFullscreen() {
  if (!playerContainerRef.value) return
  if (document.fullscreenElement === playerContainerRef.value) {
    await document.exitFullscreen()
  } else {
    await playerContainerRef.value.requestFullscreen()
  }
}

function seekTo(ms: number) {
  if (!mediaEl.value) return
  mediaEl.value.currentTime = ms / 1000
  currentTimeMs.value = ms
  void mediaEl.value.play()
}

// ---- Draggable Subtitle Position Inside Video + Right-Click Alignment ----
function setOverlayMode(mode: SubtitleOverlayMode) {
  overlayMode.value = mode
  void store.savePreferences({ subtitle_overlay_mode: mode })
}

function persistSubPos() {
  void store.savePreferences({
    subtitle_overlay_x: subPos.value.x,
    subtitle_overlay_y: subPos.value.y,
  })
}

function onSubPointerDown(e: PointerEvent) {
  if (e.button !== 0 || !videoFrameRef.value || roiEditMode.value) return
  e.stopPropagation()
  const rect = videoFrameRef.value.getBoundingClientRect()
  const pointerX = (e.clientX - rect.left) / Math.max(1, rect.width)
  const pointerY = (e.clientY - rect.top) / Math.max(1, rect.height)
  draggingSub.value = {
    offsetX: pointerX - subPos.value.x,
    offsetY: pointerY - subPos.value.y,
  }
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
}

function onSubPointerMove(e: PointerEvent) {
  if (!draggingSub.value || !videoFrameRef.value) return
  e.stopPropagation()
  const rect = videoFrameRef.value.getBoundingClientRect()
  const nx = (e.clientX - rect.left) / Math.max(1, rect.width) - draggingSub.value.offsetX
  const ny = (e.clientY - rect.top) / Math.max(1, rect.height) - draggingSub.value.offsetY
  subPos.value = {
    x: Number(Math.min(0.92, Math.max(0.08, nx)).toFixed(3)),
    y: Number(Math.min(0.94, Math.max(0.06, ny)).toFixed(3)),
  }
}

function onSubPointerUp(e: PointerEvent) {
  if (!draggingSub.value) return
  e.stopPropagation()
  draggingSub.value = null
  persistSubPos()
}

function resetSubPos() {
  subPos.value = { x: 0.5, y: 0.88 }
  persistSubPos()
}

function centerSubHorizontal() {
  subPos.value = { x: 0.5, y: subPos.value.y }
  persistSubPos()
}

function centerSubVertical() {
  subPos.value = { x: subPos.value.x, y: 0.5 }
  persistSubPos()
}

function centerSubBoth() {
  subPos.value = { x: 0.5, y: 0.5 }
  persistSubPos()
}

// ---- Interactive ROI Crop Drag ----
function onRoiPointerDown(e: PointerEvent) {
  if (!videoFrameRef.value || !roiEditMode.value) return
  e.stopPropagation()
  const rect = videoFrameRef.value.getBoundingClientRect()
  const x = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width))
  const y = Math.min(1, Math.max(0, (e.clientY - rect.top) / rect.height))
  draggingRoi.value = { startX: x, startY: y }
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
}

function onRoiPointerMove(e: PointerEvent) {
  if (!draggingRoi.value || !videoFrameRef.value) return
  const rect = videoFrameRef.value.getBoundingClientRect()
  const curX = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width))
  const curY = Math.min(1, Math.max(0, (e.clientY - rect.top) / rect.height))
  const x1 = Math.min(draggingRoi.value.startX, curX)
  const y1 = Math.min(draggingRoi.value.startY, curY)
  const w = Math.max(0.05, Math.abs(curX - draggingRoi.value.startX))
  const h = Math.max(0.05, Math.abs(curY - draggingRoi.value.startY))
  ocrParams.value.roi = {
    x: Number(x1.toFixed(3)),
    y: Number(y1.toFixed(3)),
    width: Number(Math.min(1 - x1, w).toFixed(3)),
    height: Number(Math.min(1 - y1, h).toFixed(3)),
  }
}

function onRoiPointerUp() {
  draggingRoi.value = null
}

function applyRoiPreset(preset: 'bottom' | 'top' | 'full') {
  if (preset === 'bottom') {
    ocrParams.value.roi = { x: 0.05, y: 0.72, width: 0.9, height: 0.25 }
  } else if (preset === 'top') {
    ocrParams.value.roi = { x: 0.05, y: 0.03, width: 0.9, height: 0.22 }
  } else {
    ocrParams.value.roi = { x: 0, y: 0, width: 1, height: 1 }
  }
}

// ---- Horizontal Split Resizer (Top Video Stage vs Bottom Table) ----
function onSplitPointerDown(e: PointerEvent) {
  resizingSplit.value = true
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
}

function onSplitPointerMove(e: PointerEvent) {
  if (!resizingSplit.value || !workspaceRef.value) return
  const rect = workspaceRef.value.getBoundingClientRect()
  const pct = ((e.clientY - rect.top) / Math.max(1, rect.height)) * 100
  topHeightPct.value = Math.round(Math.min(72, Math.max(26, pct)))
}

function stopSplitResize() {
  resizingSplit.value = false
}

// ---- Upload / Import / Tracks / ASR / OCR ----
function triggerUpload() {
  uploadInputRef.value?.click()
}

async function uploadMediaFile(file: File) {
  uploading.value = true
  uploadProgress.value = 0
  try {
    const form = new FormData()
    form.set('file', file, file.name)
    const created = await api.uploadSubtitleProject(form, (pct) => {
      uploadProgress.value = pct
    })
    await loadProjects()
    dirty.value = false
    selectedId.value = created.id
    current.value = created
    store.notify(t('toast.imported', { name: created.name }), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.uploadFailed'), 'error')
  } finally {
    uploading.value = false
    uploadProgress.value = 0
  }
}

async function onUploadFile(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  await uploadMediaFile(file)
  input.value = ''
}

function onDragEnter(e: DragEvent) {
  if (!e.dataTransfer?.types?.includes('Files')) return
  dragCounter.value += 1
}

function onDragLeave() {
  dragCounter.value = Math.max(0, dragCounter.value - 1)
}

function onDropFile(e: DragEvent) {
  dragCounter.value = 0
  const file = e.dataTransfer?.files?.[0]
  if (!file || uploading.value) return
  void uploadMediaFile(file)
}

function requestSelectProject(id: string) {
  if (id === selectedId.value) return
  if (dirty.value) {
    pendingSwitchProjectId.value = id
    return
  }
  selectedId.value = id
}

function confirmSwitchProject() {
  const target = pendingSwitchProjectId.value
  pendingSwitchProjectId.value = null
  if (!target) return
  dirty.value = false
  selectedId.value = target
}

async function importDesktopMedia() {
  const chosen = await pickLocalFile([
    'mp4',
    'mkv',
    'mov',
    'webm',
    'mp3',
    'wav',
    'm4a',
    'flac',
    'ogg',
    'srt',
    'vtt',
    'ass',
  ])
  if (!chosen) return
  uploading.value = true
  try {
    const created = await api.importSubtitleLocalPath(chosen)
    await loadProjects()
    selectedId.value = created.id
    current.value = created
    store.notify(t('toast.imported', { name: created.name }), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.importFailed'), 'error')
  } finally {
    uploading.value = false
  }
}

function trackLabel(track: EmbeddedSubtitleTrack): string {
  const parts = [`#${track.subtitle_index + 1}`]
  if (track.language) parts.push(track.language)
  if (track.title) parts.push(track.title)
  parts.push(track.codec_name)
  return parts.join(' · ')
}

async function extractTextTrack(track: EmbeddedSubtitleTrack, target: SubtitleWriteTarget) {
  if (!current.value) return
  extractingTrack.value = track.stream_index
  try {
    current.value = await api.extractSubtitleTrack(current.value.id, {
      stream_index: track.stream_index,
      target,
    })
    dirty.value = false
    if (target === 'translation') showTranslationCol.value = true
    await loadProjects()
    store.notify(target === 'source' ? t('toast.extractedSource') : t('toast.extractedTarget'), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.extractFailed'), 'error')
  } finally {
    extractingTrack.value = null
  }
}

function selectBitmapTrackForOcr(track: EmbeddedSubtitleTrack) {
  showInspector.value = true
  inspectorTab.value = 'ocr'
  ocrParams.value.mode = 'bitmap_track'
  ocrParams.value.stream_index = track.stream_index
}

async function startTranscribe() {
  if (!current.value) return
  try {
    await api.startTranscribe(current.value.id, params.value)
    current.value.status = 'preparing'
    current.value.progress = 2
    current.value.error_message = null
    store.notify(t('toast.transcribeStarted'), 'info')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.transcribeStartFailed'), 'error')
  }
}

async function startOcr() {
  if (!current.value) return
  try {
    await api.startSubtitleOcr(current.value.id, ocrParams.value)
    current.value.status = 'preparing'
    current.value.progress = 2
    current.value.error_message = null
    store.notify(t('toast.ocrStarted'), 'info')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.ocrStartFailed'), 'error')
  }
}

async function cancelJob() {
  if (!current.value) return
  await api.cancelTranscribe(current.value.id)
  store.notify(t('toast.cancelRequested'), 'info')
}

// ---- Subtitle Cue Editing ----
function updateCueTime(seg: TranscriptSegment, field: 'start_ms' | 'end_ms', raw: string) {
  const parsed = parseTimeInputMs(raw)
  if (parsed != null) {
    seg[field] = parsed
    dirty.value = true
  }
}

function setSpeaker(seg: TranscriptSegment, val: string) {
  seg.speaker_id = val === '__none__' ? null : val
  dirty.value = true
}

function addCue() {
  if (!current.value) return
  const last = current.value.segments[current.value.segments.length - 1]
  const start = last ? last.end_ms + 200 : currentTimeMs.value
  const newId = Date.now()
  current.value.segments.push({
    id: newId,
    start_ms: start,
    end_ms: start + 2500,
    text: '',
    translation: null,
    speaker_id: null,
    words: [],
  })
  editingCueId.value = newId
  dirty.value = true
}

function splitCue(idx: number) {
  if (!current.value) return
  const seg = current.value.segments[idx]
  if (!seg || seg.end_ms - seg.start_ms < 200) return
  const splitAt =
    currentTimeMs.value > seg.start_ms + 150 && currentTimeMs.value < seg.end_ms - 150
      ? currentTimeMs.value
      : Math.round((seg.start_ms + seg.end_ms) / 2)

  const splitStr = (s: string): [string, string] => {
    const trimmed = s.trim()
    if (!trimmed) return ['', '']
    if (trimmed.includes('\n')) {
      const [first, ...rest] = trimmed.split('\n')
      return [first.trim(), rest.join('\n').trim()]
    }
    const mid = Math.floor(trimmed.length / 2)
    return [trimmed.slice(0, mid).trim(), trimmed.slice(mid).trim()]
  }

  const [textA, textB] = splitStr(seg.text)
  const [trA, trB] = seg.translation ? splitStr(seg.translation) : ['', '']
  const origEnd = seg.end_ms
  seg.end_ms = splitAt
  seg.text = textA
  seg.translation = seg.translation ? trA || null : null

  const newSeg: TranscriptSegment = {
    id: Date.now() + Math.floor(Math.random() * 1000),
    start_ms: splitAt,
    end_ms: origEnd,
    text: textB,
    translation: trB || null,
    speaker_id: seg.speaker_id ?? null,
    words: [],
  }
  current.value.segments.splice(idx + 1, 0, newSeg)
  editingCueId.value = newSeg.id
  dirty.value = true
}

function mergeCueWithNext(idx: number) {
  if (!current.value) return
  const seg = current.value.segments[idx]
  const next = current.value.segments[idx + 1]
  if (!seg || !next) return
  seg.end_ms = Math.max(seg.end_ms, next.end_ms)
  seg.text = [seg.text.trim(), next.text.trim()].filter(Boolean).join(' ')
  if (seg.translation || next.translation) {
    seg.translation =
      [seg.translation?.trim() ?? '', next.translation?.trim() ?? ''].filter(Boolean).join(' ') ||
      null
  }
  current.value.segments.splice(idx + 1, 1)
  editingCueId.value = seg.id
  dirty.value = true
}

function applyBatchTimeShift(deltaOverride?: number) {
  if (!current.value) return
  const delta = deltaOverride ?? Number(shiftMsInput.value)
  if (!Number.isFinite(delta) || delta === 0) return
  for (const seg of current.value.segments) {
    const nextStart = Math.max(0, Math.round(seg.start_ms + delta))
    const nextEnd = Math.max(nextStart + 100, Math.round(seg.end_ms + delta))
    seg.start_ms = nextStart
    seg.end_ms = nextEnd
  }
  dirty.value = true
  showShiftDialog.value = false
  shiftMsInput.value = '0'
  store.notify(
    t('subtitle.shiftApplied', { n: current.value.segments.length, ms: delta }),
    'success',
  )
}

function removeCue(idx: number) {
  if (!current.value) return
  const removed = current.value.segments.splice(idx, 1)[0]
  if (removed && editingCueId.value === removed.id) editingCueId.value = null
  dirty.value = true
}

async function saveEdits() {
  if (!current.value) return
  saving.value = true
  try {
    current.value = await api.updateSubtitleSegments(
      current.value.id,
      current.value.segments,
      current.value.speakers,
    )
    dirty.value = false
    await loadProjects()
    store.notify(t('toast.subtitleSaved'), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.saveFailed'), 'error')
  } finally {
    saving.value = false
  }
}

async function sendToTranslate() {
  if (!current.value) return
  if (!sendProvider.value) {
    store.notify(t('toast.configureLlmFirst'), 'error')
    return
  }
  try {
    if (dirty.value) await saveEdits()
    const created = await api.sendSubtitleToTranslate(current.value.id, {
      target_language: sendTargetLang.value,
      provider: sendProvider.value,
    })
    showSendDialog.value = false
    store.notify(t('toast.sentToTranslate'), 'success')
    await router.push({ path: '/translate', query: { project: created.id } })
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.sendFailed'), 'error')
  }
}

async function syncFromTranslate() {
  if (!current.value) return
  try {
    current.value = await api.syncSubtitleFromTranslate(current.value.id)
    dirty.value = false
    showTranslationCol.value = true
    await loadProjects()
    store.notify(t('toast.syncedTranslation'), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.syncFailed'), 'error')
  }
}

async function confirmRemoveProject() {
  const target = pendingDeleteProject.value
  if (!target) return
  deletingProject.value = true
  try {
    await api.deleteSubtitleProject(target.id)
    projects.value = projects.value.filter((p) => p.id !== target.id)
    if (selectedId.value === target.id) {
      dirty.value = false
      selectedId.value = projects.value[0]?.id ?? null
    }
    pendingDeleteProject.value = null
    store.notify(t('toast.projectDeleted'), 'info')
  } finally {
    deletingProject.value = false
  }
}
</script>

<template>
  <div
    class="relative flex flex-1 flex-col overflow-hidden"
    @dragenter.prevent="onDragEnter"
    @dragover.prevent
    @dragleave.prevent="onDragLeave"
    @drop.prevent="onDropFile"
  >
    <!-- Global Drag-and-Drop Overlay -->
    <div
      v-if="isDraggingFile"
      class="pointer-events-none absolute inset-0 z-40 flex items-center justify-center bg-background/80 backdrop-blur-xs"
    >
      <div class="flex flex-col items-center gap-2 rounded-xl border-2 border-dashed border-primary bg-card px-10 py-8 shadow-xl">
        <Upload class="size-8 text-primary" />
        <span class="text-sm font-medium">{{ t('common.dropFilesHint') }}</span>
      </div>
    </div>

    <!-- Hidden File Input -->
    <input
      ref="uploadInputRef"
      type="file"
      accept="audio/*,video/*,.srt,.vtt,.ass,.ssa"
      class="hidden"
      :disabled="uploading"
      @change="onUploadFile"
    />

    <!-- Single-Row Clean Top Bar (No Double Sidebar!) -->
    <header class="flex flex-wrap items-center justify-between gap-2 border-b border-border bg-card px-4 py-2">
      <div class="flex min-w-0 items-center gap-2">
        <Select
          v-if="projects.length > 0"
          :model-value="selectedId ?? undefined"
          @update:model-value="requestSelectProject($event)"
        >
          <SelectTrigger size="sm" class="w-64 max-w-[38vw]">
            <SelectValue :placeholder="t('subtitle.selectProject')" />
          </SelectTrigger>
          <SelectContent>
            <SelectItem v-for="p in projects" :key="p.id" :value="p.id">
              {{ p.name }} ({{ p.segment_count }})
            </SelectItem>
          </SelectContent>
        </Select>

        <Button size="xs" :loading="uploading" @click="triggerUpload">
          <Upload v-if="!uploading" class="size-3.5" />
          <span>
            {{
              uploading
                ? uploadProgress > 0
                  ? t('common.uploadingPct', { pct: uploadProgress })
                  : t('common.uploading')
                : t('common.upload')
            }}
          </span>
        </Button>

        <Button
          v-if="desktopCapable"
          variant="outline"
          size="icon-xs"
          :title="t('common.localImport')"
          @click="importDesktopMedia"
        >
          <FolderOpen class="size-3.5" />
        </Button>

        <Button
          v-if="projects.length > 0"
          variant="ghost"
          size="icon-xs"
          :title="t('subtitle.manageProjects')"
          @click="showProjectsDialog = true"
        >
          <FolderKanban class="size-3.5 text-muted-foreground" />
        </Button>
      </div>

      <div v-if="current" class="flex flex-wrap items-center gap-1.5">
        <Button v-if="dirty" size="xs" :loading="saving" :title="t('subtitle.saveShortcut')" @click="saveEdits">
          <Save v-if="!saving" class="size-3.5" />
          <span>{{ t('common.save') }}</span>
        </Button>

        <Button
          variant="secondary"
          size="xs"
          :disabled="current.segments.length === 0"
          @click="showSendDialog = true"
        >
          <Languages class="size-3.5" />
          <span>{{ t('nav.translate') }}</span>
        </Button>

        <Button
          v-if="current.linked_translate_project_id"
          variant="outline"
          size="xs"
          @click="syncFromTranslate"
        >
          <RefreshCw class="size-3.5" />
          <span>{{ t('subtitle.sync') }}</span>
        </Button>

        <SubtitleExportBar
          :disabled="current.segments.length === 0"
          :build-url="(fmt, mode) => api.subtitleExportUrl(current!.id, fmt, mode)"
        />

        <Separator v-if="current.media" orientation="vertical" class="mx-0.5 h-5" />

        <Button
          v-if="current.media"
          variant="outline"
          size="icon-xs"
          :title="showInspector ? t('subtitle.hideInspector') : t('subtitle.showInspector')"
          @click="showInspector = !showInspector"
        >
          <PanelRightClose v-if="showInspector" class="size-3.5" />
          <PanelRightOpen v-else class="size-3.5" />
        </Button>
      </div>
    </header>

    <!-- Upload Progress Bar -->
    <div v-if="uploading && uploadProgress > 0" class="shrink-0 bg-card px-4 py-1">
      <Progress :model-value="uploadProgress" class="h-1" />
    </div>

    <!-- Main Workbench (Plan A: Top Video + Right Inspector / Bottom Full-Width Table) -->
    <div
      v-if="current"
      ref="workspaceRef"
      class="flex min-h-0 flex-1 flex-col overflow-hidden"
    >
      <!-- TOP PANE: Theater Video Stage + Right Inspector -->
      <div
        v-if="current.media"
        class="flex min-h-0 shrink-0 overflow-hidden"
        :style="{ height: `${topHeightPct}%` }"
      >
        <!-- Left: Video Stage + Independent Non-Obstructing Control Bar -->
        <div
          ref="playerContainerRef"
          class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-zinc-950"
        >
          <!-- Pure Video Canvas (0px Control Overlap!) -->
          <div
            ref="videoStageRef"
            class="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden p-2 select-none"
            @click="current.media.has_video && !roiEditMode && togglePlay()"
          >
            <ContextMenu v-if="current.media.has_video">
              <ContextMenuTrigger as-child :disabled="overlayMode === 'off' || roiEditMode">
                <div
                  ref="videoFrameRef"
                  class="relative overflow-hidden rounded-sm shadow-2xl"
                  :style="fittedVideoStyle"
                >
                  <video
                    ref="mediaEl"
                    :src="api.subtitleMediaUrl(current.id)"
                    playsinline
                    class="block size-full object-fill"
                    @loadedmetadata="onLoadedMetadata"
                    @timeupdate="onTimeUpdate"
                    @play="isPlaying = true"
                    @pause="isPlaying = false"
                    @ended="isPlaying = false"
                  />

                  <!-- Draggable In-Video Subtitle Preview (Right-click for Align / Reset) -->
                  <div
                    v-if="
                      overlayMode !== 'off' &&
                      !roiEditMode &&
                      activeSegment &&
                      (activeSegment.text || activeSegment.translation)
                    "
                    class="group/sub absolute z-10 max-w-[92%] -translate-x-1/2 -translate-y-1/2 rounded px-2.5 py-1 text-center transition-shadow"
                    :class="
                      draggingSub
                        ? 'cursor-grabbing border border-dashed border-white/80 bg-black/75 shadow-lg'
                        : 'cursor-grab border border-transparent hover:border-dashed hover:border-white/50'
                    "
                    :style="{ left: `${subPos.x * 100}%`, top: `${subPos.y * 100}%` }"
                    :title="t('subtitle.dragSubHint')"
                    @click.stop
                    @dblclick.stop="resetSubPos"
                    @pointerdown="onSubPointerDown"
                    @pointermove="onSubPointerMove"
                    @pointerup="onSubPointerUp"
                  >
                    <span
                      class="pointer-events-none absolute -top-5 left-1/2 flex -translate-x-1/2 items-center gap-1 whitespace-nowrap rounded bg-black/80 px-1.5 py-0.5 font-mono text-[10px] text-white/90 opacity-0 transition group-hover/sub:opacity-100"
                      :class="draggingSub ? 'opacity-100' : ''"
                    >
                      <Move class="size-2.5" />
                      <span>{{ Math.round(subPos.x * 100) }}%, {{ Math.round(subPos.y * 100) }}%</span>
                    </span>
                    <div class="pointer-events-none flex flex-col items-center gap-0.5">
                      <span
                        v-if="(overlayMode === 'source' || overlayMode === 'bilingual') && activeSegment.text"
                        class="rounded bg-black/75 px-2.5 py-0.5 text-sm leading-snug font-medium text-white shadow"
                      >
                        {{ activeSegment.text }}
                      </span>
                      <span
                        v-if="
                          (overlayMode === 'translation' || overlayMode === 'bilingual') &&
                          activeSegment.translation
                        "
                        class="rounded bg-black/75 px-2.5 py-0.5 text-xs leading-snug text-amber-200 shadow"
                      >
                        {{ activeSegment.translation }}
                      </span>
                    </div>
                  </div>

                  <!-- Interactive Hardsub ROI Crop Box (Full 0-100% Frame, Never Blocked!) -->
                  <div
                    v-if="showRoiOverlay"
                    class="absolute inset-0 z-20 select-none"
                    :class="roiEditMode ? 'pointer-events-auto cursor-crosshair' : 'pointer-events-none'"
                    @click.stop
                    @pointerdown="onRoiPointerDown"
                    @pointermove="onRoiPointerMove"
                    @pointerup="onRoiPointerUp"
                  >
                    <div
                      class="pointer-events-none absolute border-2 border-primary bg-primary/15 shadow-sm"
                      :style="{
                        left: `${ocrParams.roi.x * 100}%`,
                        top: `${ocrParams.roi.y * 100}%`,
                        width: `${ocrParams.roi.width * 100}%`,
                        height: `${ocrParams.roi.height * 100}%`,
                      }"
                    />
                  </div>
                </div>
              </ContextMenuTrigger>

              <ContextMenuContent :to="isFullscreen ? playerContainerRef : null">
                <ContextMenuItem @select="centerSubHorizontal">
                  <AlignHorizontalJustifyCenter class="size-3.5 text-muted-foreground" />
                  <span>{{ t('subtitle.centerHorizontal') }}</span>
                </ContextMenuItem>
                <ContextMenuItem @select="centerSubVertical">
                  <AlignVerticalJustifyCenter class="size-3.5 text-muted-foreground" />
                  <span>{{ t('subtitle.centerVertical') }}</span>
                </ContextMenuItem>
                <ContextMenuItem @select="centerSubBoth">
                  <Crosshair class="size-3.5 text-muted-foreground" />
                  <span>{{ t('subtitle.centerBoth') }}</span>
                </ContextMenuItem>
                <ContextMenuSeparator />
                <ContextMenuItem @select="resetSubPos">
                  <RotateCcw class="size-3.5 text-muted-foreground" />
                  <span>{{ t('subtitle.resetSubPos') }}</span>
                </ContextMenuItem>
              </ContextMenuContent>
            </ContextMenu>

            <!-- Audio-Only Media Fallback -->
            <div v-else class="flex flex-col items-center gap-3 text-zinc-400">
              <FileAudio class="size-12 opacity-60" />
              <span class="text-xs">{{ current.media.filename }}</span>
              <audio
                ref="mediaEl"
                :src="api.subtitleMediaUrl(current.id)"
                class="hidden"
                @loadedmetadata="onLoadedMetadata"
                @timeupdate="onTimeUpdate"
                @play="isPlaying = true"
                @pause="isPlaying = false"
                @ended="isPlaying = false"
              />
            </div>
          </div>

          <!-- Dedicated Non-Obstructing Player Control Bar -->
          <div class="shrink-0 space-y-1.5 border-t border-border bg-card px-3.5 py-2">
            <!-- Full-Width Scrubber Slider -->
            <Slider
              :model-value="currentTimeMs"
              :min="0"
              :max="Math.max(1000, effectiveDurationMs)"
              :step="50"
              @update:model-value="onScrubUpdate"
              @commit="onScrubCommit"
            />

            <!-- Transport + Volume + Subtitle Overlay + Fullscreen -->
            <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
              <div class="flex items-center gap-1">
                <Button variant="ghost" size="icon-xs" :title="t('subtitle.playPause')" @click="togglePlay">
                  <Pause v-if="isPlaying" class="size-4" />
                  <Play v-else class="size-4" />
                </Button>
                <Button variant="ghost" size="icon-xs" :title="t('subtitle.seekBack')" @click="nudgeTime(-2000)">
                  <SkipBack class="size-3.5" />
                </Button>
                <Button variant="ghost" size="icon-xs" :title="t('subtitle.seekForward')" @click="nudgeTime(2000)">
                  <SkipForward class="size-3.5" />
                </Button>
                <span class="ml-1 font-mono text-[11px] text-muted-foreground">
                  {{ formatTimeMs(currentTimeMs) }} / {{ formatTimeMs(effectiveDurationMs) }}
                </span>
              </div>

              <div class="flex items-center gap-2">
                <!-- Subtitle Overlay Mode Picker -->
                <div v-if="current.media.has_video" class="flex items-center gap-1">
                  <Subtitles class="size-3.5 text-muted-foreground" />
                  <Select
                    :model-value="overlayMode"
                    @update:model-value="setOverlayMode($event as SubtitleOverlayMode)"
                  >
                    <SelectTrigger size="sm" class="h-6 w-20 px-2 text-[11px]">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="off">{{ t('subtitle.overlayOff') }}</SelectItem>
                      <SelectItem value="source">{{ t('subtitle.overlaySource') }}</SelectItem>
                      <SelectItem value="translation">{{ t('subtitle.overlayTranslation') }}</SelectItem>
                      <SelectItem value="bilingual">{{ t('subtitle.overlayBilingual') }}</SelectItem>
                    </SelectContent>
                  </Select>
                  <Button
                    v-if="overlayMode !== 'off' && subPosMoved"
                    variant="ghost"
                    size="icon-xs"
                    class="size-6"
                    :title="t('subtitle.resetSubPos')"
                    @click="resetSubPos"
                  >
                    <RotateCcw class="size-3" />
                  </Button>
                </div>

                <!-- Playback Rate -->
                <Select :model-value="playbackRate" @update:model-value="setRate">
                  <SelectTrigger size="sm" class="h-6 w-16 px-2 font-mono text-[11px]">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem v-for="r in playbackRates" :key="r" :value="r">
                      {{ r }}x
                    </SelectItem>
                  </SelectContent>
                </Select>

                <!-- Volume -->
                <div class="flex items-center gap-1.5">
                  <Button variant="ghost" size="icon-xs" class="size-6" @click="toggleMute">
                    <VolumeX v-if="muted || volume === 0" class="size-3.5" />
                    <Volume2 v-else class="size-3.5" />
                  </Button>
                  <Slider
                    :model-value="muted ? 0 : volume"
                    :min="0"
                    :max="1"
                    :step="0.05"
                    class="w-16"
                    @update:model-value="onVolumeChange"
                  />
                </div>

                <!-- Fullscreen -->
                <Button
                  v-if="current.media.has_video"
                  variant="ghost"
                  size="icon-xs"
                  class="size-6"
                  :title="t('subtitle.fullscreen')"
                  @click="toggleFullscreen"
                >
                  <Minimize v-if="isFullscreen" class="size-3.5" />
                  <Maximize v-else class="size-3.5" />
                </Button>
              </div>
            </div>
          </div>
        </div>

        <!-- Right: Collapsible Compact Inspector (ASR / OCR / Speakers / Embedded Tracks) -->
        <aside
          v-if="showInspector"
          class="flex w-80 shrink-0 flex-col overflow-hidden border-l border-border bg-card"
        >
          <div class="border-b border-border p-2">
            <Tabs
              :model-value="inspectorTab"
              @update:model-value="inspectorTab = $event as 'asr' | 'ocr' | 'speakers'"
            >
              <TabsList class="w-full">
                <TabsTrigger value="asr" class="flex-1">
                  <Captions class="size-3.5" />
                  <span>{{ t('subtitle.tabAsr') }}</span>
                </TabsTrigger>
                <TabsTrigger value="ocr" class="flex-1">
                  <ScanText class="size-3.5" />
                  <span>{{ t('subtitle.tabOcr') }}</span>
                </TabsTrigger>
                <TabsTrigger value="speakers" class="flex-1">
                  <Users class="size-3.5" />
                  <span>{{ t('subtitle.tabSpeakers', { n: current.speakers.length }) }}</span>
                </TabsTrigger>
              </TabsList>
            </Tabs>
          </div>

          <div class="flex-1 space-y-3 overflow-y-auto p-3 text-xs">
            <!-- Embedded Tracks Quick Section (when video contains subtitle streams) -->
            <div
              v-if="embeddedTracks.length > 0 && inspectorTab !== 'speakers'"
              class="space-y-1.5 rounded-md border border-border bg-muted/30 p-2.5"
            >
              <div class="flex items-center gap-1.5 font-medium text-muted-foreground">
                <FileText class="size-3.5" />
                <span>{{ t('subtitle.embeddedTracks', { n: embeddedTracks.length }) }}</span>
              </div>
              <div
                v-for="track in embeddedTracks"
                :key="track.stream_index"
                class="flex flex-col gap-1.5 rounded border border-border bg-background p-2"
              >
                <div class="flex items-center gap-1.5">
                  <Badge :variant="track.kind === 'text' ? 'secondary' : 'outline'" class="px-1.5 py-0 text-[10px]">
                    {{ track.kind === 'text' ? t('subtitle.trackText') : t('subtitle.trackBitmap') }}
                  </Badge>
                  <span class="truncate text-[11px]">{{ trackLabel(track) }}</span>
                </div>
                <div class="flex items-center gap-1.5">
                  <template v-if="track.kind === 'text'">
                    <Button
                      variant="secondary"
                      size="xs"
                      class="h-6 flex-1 text-[11px]"
                      :loading="extractingTrack === track.stream_index"
                      @click="extractTextTrack(track, 'source')"
                    >
                      {{ t('subtitle.extractSource') }}
                    </Button>
                    <Button
                      variant="outline"
                      size="xs"
                      class="h-6 flex-1 text-[11px]"
                      :loading="extractingTrack === track.stream_index"
                      @click="extractTextTrack(track, 'translation')"
                    >
                      {{ t('subtitle.extractTranslation') }}
                    </Button>
                  </template>
                  <Button
                    v-else
                    variant="secondary"
                    size="xs"
                    class="h-6 flex-1 text-[11px]"
                    @click="selectBitmapTrackForOcr(track)"
                  >
                    <ScanText class="size-3" />
                    <span>{{ t('subtitle.selectTrackOcr') }}</span>
                  </Button>
                </div>
              </div>
            </div>

            <!-- Inspector Tab 1: ASR -->
            <div v-if="inspectorTab === 'asr'" class="space-y-3">
              <Tabs
                :model-value="params.backend"
                @update:model-value="params.backend = $event as AsrBackendKind"
              >
                <TabsList class="w-full">
                  <TabsTrigger value="local" class="flex-1">
                    <Cpu class="size-3.5" />
                    <span>{{ t('subtitle.local') }}</span>
                  </TabsTrigger>
                  <TabsTrigger value="cloud" class="flex-1">
                    <Cloud class="size-3.5" />
                    <span>{{ t('subtitle.remote') }}</span>
                  </TabsTrigger>
                </TabsList>
              </Tabs>

              <div class="space-y-1.5">
                <Label>{{ params.backend === 'local' ? t('subtitle.localModel') : t('subtitle.remoteAsr') }}</Label>
                <Select v-if="params.backend === 'cloud'" v-model="params.asr_provider">
                  <SelectTrigger size="sm">
                    <SelectValue :placeholder="t('subtitle.selectRemoteAsr')" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem v-for="name in asrProviderNames" :key="name" :value="name">
                      {{ name }}
                    </SelectItem>
                  </SelectContent>
                </Select>
                <Select v-else v-model="params.local_model">
                  <SelectTrigger size="sm">
                    <SelectValue :placeholder="t('subtitle.selectLocalModel')" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem v-for="m in localAsrModels" :key="m.id" :value="m.id">
                      {{ m.id }}{{ m.downloaded ? ' ✓' : '' }}
                    </SelectItem>
                  </SelectContent>
                </Select>
              </div>

              <div class="space-y-1.5">
                <Label>{{ t('common.language') }}</Label>
                <Select v-model="params.language">
                  <SelectTrigger size="sm">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem v-for="l in asrLanguages" :key="l.value" :value="l.value">
                      {{ l.label }}
                    </SelectItem>
                  </SelectContent>
                </Select>
              </div>

              <div
                v-if="params.backend === 'local'"
                class="flex items-center justify-between rounded-md border border-border px-3 py-2"
              >
                <label class="flex cursor-pointer items-center gap-2">
                  <Switch v-model="params.enable_diarize" />
                  <span>{{ t('subtitle.speakerLabel') }}</span>
                </label>
                <label class="flex cursor-pointer items-center gap-2">
                  <Switch v-model="params.enable_vad" />
                  <span>{{ t('subtitle.vadLabel') }}</span>
                </label>
              </div>

              <Button v-if="!isRunning" size="sm" class="w-full" @click="startTranscribe">
                <Play class="size-3.5" />
                <span>{{ t('subtitle.startTranscribe') }}</span>
              </Button>
              <Button v-else variant="destructive" size="sm" class="w-full" @click="cancelJob">
                <Square class="size-3.5" />
                <span>{{ t('common.stop') }}</span>
              </Button>
            </div>

            <!-- Inspector Tab 2: Subtitle OCR -->
            <div v-else-if="inspectorTab === 'ocr'" class="space-y-3">
              <div class="grid grid-cols-2 gap-2">
                <div class="space-y-1">
                  <Label>{{ t('subtitle.ocrSource') }}</Label>
                  <Select
                    :model-value="ocrParams.mode"
                    @update:model-value="ocrParams.mode = $event as OcrMode"
                  >
                    <SelectTrigger size="sm">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="hardsub">{{ t('subtitle.ocrHardsub') }}</SelectItem>
                      <SelectItem value="bitmap_track" :disabled="bitmapTracks.length === 0">
                        {{ t('subtitle.ocrBitmapTrack', { n: bitmapTracks.length }) }}
                      </SelectItem>
                    </SelectContent>
                  </Select>
                </div>

                <div class="space-y-1">
                  <Label>{{ t('subtitle.ocrWriteTo') }}</Label>
                  <Select
                    :model-value="ocrParams.target"
                    @update:model-value="ocrParams.target = $event as SubtitleWriteTarget"
                  >
                    <SelectTrigger size="sm">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="source">{{ t('common.source') }}</SelectItem>
                      <SelectItem value="translation">{{ t('common.target') }}</SelectItem>
                    </SelectContent>
                  </Select>
                </div>
              </div>

              <div v-if="ocrParams.mode === 'bitmap_track' && bitmapTracks.length > 0" class="space-y-1">
                <Label>{{ t('subtitle.ocrBitmapSelect') }}</Label>
                <Select
                  :model-value="String(ocrParams.stream_index ?? bitmapTracks[0].stream_index)"
                  @update:model-value="ocrParams.stream_index = Number($event)"
                >
                  <SelectTrigger size="sm">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem
                      v-for="t in bitmapTracks"
                      :key="t.stream_index"
                      :value="String(t.stream_index)"
                    >
                      {{ trackLabel(t) }}
                    </SelectItem>
                  </SelectContent>
                </Select>
              </div>

              <Tabs
                :model-value="ocrParams.backend"
                @update:model-value="ocrParams.backend = $event as OcrBackendKind"
              >
                <TabsList class="w-full">
                  <TabsTrigger value="local" class="flex-1">
                    <Cpu class="size-3.5" />
                    <span>{{ t('subtitle.localOcr') }}</span>
                  </TabsTrigger>
                  <TabsTrigger value="remote" class="flex-1">
                    <Cloud class="size-3.5" />
                    <span>{{ t('subtitle.remoteVision') }}</span>
                  </TabsTrigger>
                </TabsList>
              </Tabs>

              <div class="space-y-1">
                <Label>{{ ocrParams.backend === 'local' ? t('subtitle.ocrLangModel') : t('subtitle.ocrVisionLlm') }}</Label>
                <Select v-if="ocrParams.backend === 'local'" v-model="ocrParams.local_model">
                  <SelectTrigger size="sm">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem v-for="m in localOcrModels" :key="m.id" :value="m.id">
                      {{ ocrModelLabel(m.id) }}{{ m.downloaded ? ' ✓' : '' }}
                    </SelectItem>
                  </SelectContent>
                </Select>
                <Select v-else v-model="ocrParams.llm_provider">
                  <SelectTrigger size="sm">
                    <SelectValue :placeholder="t('subtitle.selectVisionModel')" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem v-for="name in ocrLlmProviderNames" :key="name" :value="name">
                      {{ name }}
                    </SelectItem>
                  </SelectContent>
                </Select>
              </div>

              <!-- Hardsub ROI + FPS -->
              <div
                v-if="ocrParams.mode === 'hardsub'"
                class="space-y-2 rounded-md border border-border bg-muted/30 p-2.5"
              >
                <div class="flex items-center justify-between">
                  <span class="flex items-center gap-1 font-medium text-muted-foreground">
                    <Crop class="size-3.5" />
                    <span>{{ t('subtitle.roiArea') }}</span>
                  </span>
                  <Select
                    :model-value="String(ocrParams.fps)"
                    @update:model-value="ocrParams.fps = Number($event)"
                  >
                    <SelectTrigger size="sm" class="h-6 w-20 px-2 text-[11px]">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="1">1 fps</SelectItem>
                      <SelectItem value="2">2 fps</SelectItem>
                      <SelectItem value="3">3 fps</SelectItem>
                    </SelectContent>
                  </Select>
                </div>
                <div class="flex items-center gap-1.5">
                  <Button
                    :variant="roiEditMode ? 'default' : 'secondary'"
                    size="xs"
                    class="h-6 flex-1 text-[11px]"
                    @click="roiEditMode = !roiEditMode"
                  >
                    {{ roiEditMode ? t('subtitle.roiDone') : t('subtitle.roiSelect') }}
                  </Button>
                  <Button variant="outline" size="xs" class="h-6 px-2 text-[11px]" @click="applyRoiPreset('bottom')">
                    {{ t('subtitle.roiBottom') }}
                  </Button>
                  <Button variant="outline" size="xs" class="h-6 px-2 text-[11px]" @click="applyRoiPreset('top')">
                    {{ t('subtitle.roiTop') }}
                  </Button>
                  <Button variant="outline" size="xs" class="h-6 px-2 text-[11px]" @click="applyRoiPreset('full')">
                    {{ t('subtitle.roiFull') }}
                  </Button>
                </div>
              </div>

              <Button v-if="!isRunning" size="sm" class="w-full" @click="startOcr">
                <ScanText class="size-3.5" />
                <span>{{ t('subtitle.startOcr') }}</span>
              </Button>
              <Button v-else variant="destructive" size="sm" class="w-full" @click="cancelJob">
                <Square class="size-3.5" />
                <span>{{ t('common.stop') }}</span>
              </Button>
            </div>

            <!-- Inspector Tab 3: Speakers -->
            <div v-else class="space-y-2">
              <div
                v-if="current.speakers.length === 0"
                class="rounded-md border border-dashed border-border p-6 text-center text-muted-foreground"
              >
                {{ t('subtitle.noSpeakers') }}
              </div>
              <div
                v-for="sp in current.speakers"
                :key="sp.id"
                class="flex items-center gap-2"
              >
                <span class="size-3 shrink-0 rounded-full" :style="{ backgroundColor: sp.color }" />
                <Input
                  :model-value="sp.name"
                  class="h-7 flex-1 text-xs"
                  @update:model-value="sp.name = $event; dirty = true"
                />
                <Badge variant="secondary" class="px-1.5 py-0 text-[10px]">
                  {{ speakerSegmentCount(sp.id) }}
                </Badge>
              </div>
            </div>

            <!-- Live Job Progress / Error -->
            <div v-if="isRunning" class="space-y-1.5 rounded-md border border-border bg-muted/40 p-2.5">
              <div class="flex items-center justify-between text-[11px] text-muted-foreground">
                <span class="truncate">{{ current.stage_label || t('subtitle.processing') }}</span>
                <span class="font-mono">{{ current.progress }}%</span>
              </div>
              <Progress :model-value="current.progress" />
            </div>

            <div
              v-if="current.status === 'failed' && current.error_message"
              class="rounded-md border border-destructive/30 bg-destructive/10 p-2.5 text-[11px] text-destructive"
            >
              {{ current.error_message }}
            </div>
          </div>
        </aside>
      </div>

      <!-- Draggable Horizontal Divider -->
      <div
        v-if="current.media"
        class="group flex h-2.5 shrink-0 cursor-row-resize items-center justify-center border-y border-border bg-muted/40 select-none hover:bg-muted"
        :title="t('subtitle.dragHeightHint')"
        @pointerdown="onSplitPointerDown"
        @pointermove="onSplitPointerMove"
        @pointerup="stopSplitResize"
        @pointercancel="stopSplitResize"
      >
        <div class="h-1 w-14 rounded-full bg-muted-foreground/30 transition group-hover:bg-foreground/50" />
      </div>

      <!-- BOTTOM PANE: Full-Width Compact Subtitle Table -->
      <div class="flex min-h-0 flex-1 flex-col overflow-hidden bg-background">
        <!-- Table Toolbar -->
        <div class="flex flex-wrap items-center justify-between gap-2 border-b border-border bg-card px-4 py-1.5 text-xs">
          <div class="flex items-center gap-3">
            <span class="font-medium">{{ t('subtitle.cuesCount', { n: filteredSegments.length }) }}</span>
            <div class="relative flex items-center">
              <Search class="pointer-events-none absolute left-2 size-3 text-muted-foreground" />
              <Input
                v-model="cueSearch"
                :placeholder="t('subtitle.searchCues')"
                class="h-7 w-48 pl-7 text-xs"
              />
            </div>
          </div>

          <div class="flex items-center gap-3">
            <label class="flex cursor-pointer items-center gap-1.5 text-muted-foreground">
              <Switch v-model="showTranslationCol" />
              <span>{{ t('subtitle.translationCol') }}</span>
            </label>
            <label class="flex cursor-pointer items-center gap-1.5 text-muted-foreground">
              <Switch v-model="followPlayback" />
              <span>{{ t('subtitle.followPlayback') }}</span>
            </label>
            <Button
              variant="outline"
              size="xs"
              :disabled="current.segments.length === 0"
              @click="showShiftDialog = true"
            >
              <Clock class="size-3.5" />
              <span>{{ t('subtitle.shiftTime') }}</span>
            </Button>
            <Button variant="outline" size="xs" @click="addCue">
              <Plus class="size-3.5" />
              <span>{{ t('subtitle.addCue') }}</span>
            </Button>
          </div>
        </div>

        <!-- Column Header -->
        <div class="flex items-center gap-2 border-b border-border bg-muted/30 px-4 py-1.5 text-[11px] font-medium text-muted-foreground">
          <span class="w-12 shrink-0">#</span>
          <span class="w-48 shrink-0">{{ t('subtitle.colTime') }}</span>
          <span v-if="current.speakers.length > 0" class="w-28 shrink-0">{{ t('subtitle.colSpeaker') }}</span>
          <span class="min-w-0 flex-1">{{ t('common.source') }}</span>
          <span v-if="showTranslationCol" class="min-w-0 flex-1">{{ t('common.target') }}</span>
          <span class="w-20 shrink-0" />
        </div>

        <!-- Compact Lightweight Click-to-Edit Table Rows -->
        <div ref="cueListRef" class="flex-1 divide-y divide-border overflow-y-auto">
          <div
            v-if="filteredSegments.length === 0"
            class="p-10 text-center text-xs text-muted-foreground"
          >
            {{ t('subtitle.emptyCues') }}
          </div>

          <div
            v-for="{ seg, idx } in filteredSegments"
            :key="seg.id"
            :data-cue-id="seg.id"
            class="group flex items-center gap-2 px-4 py-1.5 text-xs transition"
            :class="[
              activeSegment?.id === seg.id
                ? 'border-l-2 border-l-primary bg-accent/60'
                : 'border-l-2 border-l-transparent hover:bg-muted/30',
              editingCueId === seg.id ? 'bg-muted/40' : '',
            ]"
            @click="editingCueId = seg.id"
          >
            <!-- Cue Index + Play -->
            <div class="w-12 shrink-0">
              <Button
                variant="ghost"
                size="xs"
                class="h-6 px-1.5 font-mono text-[11px]"
                @click.stop="seekTo(seg.start_ms)"
              >
                {{ idx + 1 }} ▶
              </Button>
            </div>

            <!-- Active Editing Row: Mount Full Controls -->
            <template v-if="editingCueId === seg.id">
              <div class="flex w-48 shrink-0 items-center gap-1" @click.stop>
                <Input
                  :model-value="formatTimeMs(seg.start_ms)"
                  class="h-7 w-[88px] px-1.5 font-mono text-[11px]"
                  @change="updateCueTime(seg, 'start_ms', ($event.target as HTMLInputElement).value)"
                />
                <span class="text-muted-foreground/60">→</span>
                <Input
                  :model-value="formatTimeMs(seg.end_ms)"
                  class="h-7 w-[88px] px-1.5 font-mono text-[11px]"
                  @change="updateCueTime(seg, 'end_ms', ($event.target as HTMLInputElement).value)"
                />
              </div>

              <div v-if="current.speakers.length > 0" class="flex w-28 shrink-0 items-center gap-1.5" @click.stop>
                <span
                  class="size-2 shrink-0 rounded-full"
                  :style="{
                    backgroundColor: seg.speaker_id
                      ? (speakerColorMap[seg.speaker_id] ?? 'var(--muted-foreground)')
                      : 'transparent',
                  }"
                />
                <Select
                  :model-value="seg.speaker_id ?? '__none__'"
                  @update:model-value="setSpeaker(seg, $event)"
                >
                  <SelectTrigger size="sm" class="h-7 px-1.5 text-[11px]">
                    <SelectValue placeholder="—" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="__none__">{{ t('common.none') }}</SelectItem>
                    <SelectItem v-for="sp in current.speakers" :key="sp.id" :value="sp.id">
                      {{ sp.name }}
                    </SelectItem>
                  </SelectContent>
                </Select>
              </div>

              <div class="min-w-0 flex-1" @click.stop>
                <Input
                  :model-value="seg.text"
                  :placeholder="t('common.source')"
                  class="h-7 px-2 text-xs"
                  @update:model-value="seg.text = $event; dirty = true"
                  @keydown.escape="editingCueId = null"
                />
              </div>

              <div v-if="showTranslationCol" class="min-w-0 flex-1" @click.stop>
                <Input
                  :model-value="seg.translation ?? ''"
                  :placeholder="t('common.target')"
                  class="h-7 px-2 text-xs"
                  @update:model-value="seg.translation = $event || null; dirty = true"
                  @keydown.escape="editingCueId = null"
                />
              </div>
            </template>

            <!-- Idle Row: Zero Heavy Inputs (Silky Smooth for 2000+ Cues) -->
            <template v-else>
              <div class="flex w-48 shrink-0 items-center gap-1 font-mono text-[11px] text-muted-foreground">
                <span class="w-[88px] px-1.5">{{ formatTimeMs(seg.start_ms) }}</span>
                <span class="opacity-50">→</span>
                <span class="w-[88px] px-1.5">{{ formatTimeMs(seg.end_ms) }}</span>
              </div>

              <div v-if="current.speakers.length > 0" class="flex w-28 shrink-0 items-center gap-1.5 truncate text-[11px]">
                <span
                  class="size-2 shrink-0 rounded-full"
                  :style="{
                    backgroundColor: seg.speaker_id
                      ? (speakerColorMap[seg.speaker_id] ?? 'var(--muted-foreground)')
                      : 'transparent',
                  }"
                />
                <span class="truncate text-muted-foreground">
                  {{ seg.speaker_id ? (speakerNameMap[seg.speaker_id] ?? seg.speaker_id) : '—' }}
                </span>
              </div>

              <div class="min-w-0 flex-1 cursor-text truncate px-2 py-1">
                <span v-if="seg.text">{{ seg.text }}</span>
                <span v-else class="italic text-muted-foreground/50">{{ t('subtitle.clickToEdit') }}</span>
              </div>

              <div v-if="showTranslationCol" class="min-w-0 flex-1 cursor-text truncate px-2 py-1">
                <span v-if="seg.translation">{{ seg.translation }}</span>
                <span v-else class="italic text-muted-foreground/40">—</span>
              </div>
            </template>

            <!-- Row Actions: Split / Merge / Delete -->
            <div class="flex w-20 shrink-0 items-center justify-end gap-0.5" @click.stop>
              <Button
                variant="ghost"
                size="icon-xs"
                class="size-6 opacity-0 transition group-hover:opacity-100"
                :class="editingCueId === seg.id ? 'opacity-100' : ''"
                :title="t('subtitle.splitCue')"
                @click="splitCue(idx)"
              >
                <Scissors class="size-3 text-muted-foreground" />
              </Button>
              <Button
                v-if="idx < current.segments.length - 1"
                variant="ghost"
                size="icon-xs"
                class="size-6 opacity-0 transition group-hover:opacity-100"
                :class="editingCueId === seg.id ? 'opacity-100' : ''"
                :title="t('subtitle.mergeNextCue')"
                @click="mergeCueWithNext(idx)"
              >
                <Merge class="size-3 text-muted-foreground" />
              </Button>
              <Button
                variant="ghost"
                size="icon-xs"
                class="size-6 opacity-0 transition group-hover:opacity-100"
                :class="editingCueId === seg.id ? 'opacity-100' : ''"
                @click="removeCue(idx)"
              >
                <Trash2 class="size-3.5 text-destructive" />
              </Button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- Empty State -->
    <div v-else class="flex flex-1 flex-col items-center justify-center gap-4 text-muted-foreground">
      <Captions class="size-11 opacity-35" />
      <div class="flex items-center gap-2">
        <Button size="sm" :loading="uploading" @click="triggerUpload">
          <Upload v-if="!uploading" class="size-4" />
          <span>{{ t('subtitle.emptyCta') }}</span>
        </Button>
        <Button v-if="desktopCapable" variant="outline" size="sm" @click="importDesktopMedia">
          <FolderOpen class="size-4" />
          <span>{{ t('common.localImport') }}</span>
        </Button>
      </div>
    </div>

    <!-- Projects Manager Dialog -->
    <Dialog v-model:open="showProjectsDialog" :title="t('subtitle.projectsTitle')">
      <div class="max-h-80 space-y-2 overflow-y-auto">
        <Card
          v-for="p in projects"
          :key="p.id"
          class="flex cursor-pointer flex-row items-center justify-between gap-2 p-3 transition"
          :class="p.id === selectedId ? 'border-foreground/40 bg-accent/50' : 'hover:border-foreground/20'"
          @click="showProjectsDialog = false; requestSelectProject(p.id)"
        >
          <div class="min-w-0">
            <div class="truncate text-sm font-medium">{{ p.name }}</div>
            <div class="mt-0.5 text-[11px] text-muted-foreground">
              {{
                t('subtitle.itemSummary', {
                  count: p.segment_count,
                  translated: p.translated_count,
                  status: t(`status.${p.status}`),
                })
              }}
            </div>
          </div>
          <Button variant="ghost" size="icon-xs" @click.stop="pendingDeleteProject = p">
            <Trash2 class="size-3.5 text-destructive" />
          </Button>
        </Card>
      </div>
    </Dialog>

    <!-- Batch Time Shift Dialog -->
    <Dialog
      v-model:open="showShiftDialog"
      :title="t('subtitle.shiftTimeTitle')"
      :description="t('subtitle.shiftTimeDesc')"
      class="max-w-md"
    >
      <div class="space-y-3">
        <div class="flex flex-wrap gap-1.5">
          <Button variant="outline" size="xs" @click="applyBatchTimeShift(-500)">-500ms</Button>
          <Button variant="outline" size="xs" @click="applyBatchTimeShift(-100)">-100ms</Button>
          <Button variant="outline" size="xs" @click="applyBatchTimeShift(100)">+100ms</Button>
          <Button variant="outline" size="xs" @click="applyBatchTimeShift(500)">+500ms</Button>
        </div>
        <div class="space-y-1.5">
          <Label>{{ t('subtitle.shiftMsLabel') }}</Label>
          <Input
            v-model="shiftMsInput"
            type="number"
            step="50"
            @keydown.enter.prevent="applyBatchTimeShift()"
          />
        </div>
      </div>
      <div class="flex justify-end gap-2 pt-2">
        <Button variant="outline" size="sm" @click="showShiftDialog = false">{{ t('common.cancel') }}</Button>
        <Button size="sm" @click="applyBatchTimeShift()">{{ t('common.confirm') }}</Button>
      </div>
    </Dialog>

    <!-- Unsaved Edits Switch Guard -->
    <ConfirmDialog
      :open="!!pendingSwitchProjectId"
      :title="t('common.unsavedTitle')"
      :description="t('common.unsavedDesc')"
      :confirm-text="t('common.discardAndContinue')"
      @update:open="!$event && (pendingSwitchProjectId = null)"
      @confirm="confirmSwitchProject"
    />

    <!-- Delete Project Confirmation -->
    <ConfirmDialog
      :open="!!pendingDeleteProject"
      :title="t('common.confirmDeleteTitle')"
      :description="t('common.confirmDeleteProject', { name: pendingDeleteProject?.name ?? '' })"
      :loading="deletingProject"
      @update:open="!$event && (pendingDeleteProject = null)"
      @confirm="confirmRemoveProject"
    />

    <!-- Send to Translate Dialog -->
    <Dialog v-model:open="showSendDialog" :title="t('subtitle.sendToTranslateTitle')">
      <div class="space-y-4">
        <div class="space-y-1.5">
          <Label>{{ t('translate.targetLang') }}</Label>
          <Select v-model="sendTargetLang">
            <SelectTrigger>
              <SelectValue :placeholder="t('translate.targetLang')" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem v-for="l in store.languages" :key="l.code" :value="l.code">
                {{ l.name }}
              </SelectItem>
            </SelectContent>
          </Select>
        </div>

        <div class="space-y-1.5">
          <Label>LLM</Label>
          <Select v-model="sendProvider">
            <SelectTrigger>
              <SelectValue :placeholder="t('translate.selectLlm')" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem v-for="name in llmProviderNames" :key="name" :value="name">
                {{ name }}
              </SelectItem>
            </SelectContent>
          </Select>
        </div>
      </div>

      <div class="flex justify-end gap-2 pt-2">
        <Button variant="outline" size="sm" @click="showSendDialog = false">{{ t('common.cancel') }}</Button>
        <Button size="sm" @click="sendToTranslate">{{ t('common.confirm') }}</Button>
      </div>
    </Dialog>
  </div>
</template>
