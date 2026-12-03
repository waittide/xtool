<script setup lang="ts">
import {
  Captions,
  ChevronDown,
  ChevronUp,
  Cloud,
  Columns2,
  Cpu,
  Crop,
  Eye,
  EyeOff,
  FileAudio,
  FileText,
  FolderOpen,
  Languages,
  PanelLeftClose,
  PanelLeftOpen,
  Play,
  Plus,
  RefreshCw,
  Rows2,
  Save,
  ScanText,
  Square,
  Trash2,
  Upload,
} from 'lucide-vue-next'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import SubtitleExportBar from '@/components/SubtitleExportBar.vue'
import {
  Badge,
  Button,
  Card,
  Dialog,
  Input,
  Label,
  Progress,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Switch,
  Tabs,
  TabsList,
  TabsTrigger,
  Textarea,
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
  SubtitleProject,
  SubtitleProjectSummary,
  SubtitleWriteTarget,
  TranscribeParams,
  TranscriptSegment,
} from '@/types/api'

const store = useSystemStore()
const router = useRouter()

const projects = ref<SubtitleProjectSummary[]>([])
const showProjectList = ref(true)
const showTools = ref(true)
const layoutMode = ref<'horizontal' | 'vertical'>('horizontal')
const splitRatio = ref(56) // percentage allocated to media pane
const showVideoSubtitleOverlay = ref(true)

const selectedId = ref<string | null>(null)
const current = ref<SubtitleProject | null>(null)
const uploading = ref(false)
const extractingTrack = ref<number | null>(null)
const dirty = ref(false)
const saving = ref(false)
const uploadInputRef = ref<HTMLInputElement | null>(null)

// Action panel mode: ASR vs OCR
const workMode = ref<'asr' | 'ocr'>('asr')

// Media player sync, split resizer & interactive ROI overlay
const workspaceRef = ref<HTMLElement | null>(null)
const mediaEl = ref<HTMLMediaElement | null>(null)
const roiStageEl = ref<HTMLElement | null>(null)
const currentTimeMs = ref(0)
const roiEditMode = ref(false)
const draggingRoi = ref<{ startX: number; startY: number } | null>(null)
const resizingSplit = ref(false)

// ASR Transcribe form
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

// Subtitle OCR form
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

// Send to translate dialog
const showSendDialog = ref(false)
const sendTargetLang = ref('zh-Hans')
const sendProvider = ref('')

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

const showRoiOverlay = computed(
  () =>
    workMode.value === 'ocr' &&
    ocrParams.value.mode === 'hardsub' &&
    !!current.value?.media?.has_video,
)

const mediaPaneStyle = computed(() =>
  layoutMode.value === 'horizontal'
    ? { width: `${splitRatio.value}%` }
    : { height: `${splitRatio.value}%` },
)

const ocrModelLabels: Record<string, string> = {
  'ocr-chinese': '中文 / 日文 / 英文 (v5)',
  'ocr-english': '英语 (v5)',
  'ocr-latin': '拉丁语系 32 语 (v5)',
  'ocr-korean': '韩语 (v5)',
  'ocr-eslav': '俄/乌/保/白斯拉夫 (v5)',
  'ocr-thai': '泰语 (v5)',
  'ocr-greek': '希腊语 (v5)',
  'ocr-arabic': '阿拉伯/波斯/乌尔都 (v3)',
  'ocr-hindi': '印地/梵文/尼泊尔 (v3)',
  'ocr-tamil': '泰米尔语 (v3)',
  'ocr-telugu': '泰卢固语 (v3)',
}

const asrLanguages = [
  { value: 'auto', label: '自动检测' },
  { value: 'zh', label: '中文' },
  { value: 'en', label: 'English' },
  { value: 'ja', label: '日本語' },
  { value: 'ko', label: '한국어' },
  { value: 'fr', label: 'Français' },
  { value: 'de', label: 'Deutsch' },
  { value: 'es', label: 'Español' },
  { value: 'ru', label: 'Русский' },
]

let unsubSse: (() => void) | null = null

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

onMounted(async () => {
  params.value.backend = store.localAsrEnabled ? 'local' : 'cloud'
  params.value.asr_provider = store.preferences.default_asr_provider || asrProviderNames.value[0] || ''
  params.value.local_model = store.preferences.default_local_asr_model || 'sense-voice'
  ocrParams.value.backend = store.localOcrEnabled ? 'local' : 'remote'
  ocrParams.value.local_model = store.preferences.default_local_ocr_model || 'ocr-chinese'
  ocrParams.value.llm_provider =
    store.preferences.default_remote_ocr_provider || ocrLlmProviderNames.value[0] || ''
  sendProvider.value = store.preferences.default_llm_provider || llmProviderNames.value[0] || ''

  await loadProjects()
  await loadCurrent()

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
  stopSplitResize()
})

watch(selectedId, () => {
  currentTimeMs.value = 0
  void loadCurrent()
})

function toggleLayoutMode() {
  if (layoutMode.value === 'horizontal') {
    layoutMode.value = 'vertical'
    splitRatio.value = 48
  } else {
    layoutMode.value = 'horizontal'
    splitRatio.value = 56
  }
}

function onSplitPointerDown(e: PointerEvent) {
  resizingSplit.value = true
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
}

function onSplitPointerMove(e: PointerEvent) {
  if (!resizingSplit.value || !workspaceRef.value) return
  const rect = workspaceRef.value.getBoundingClientRect()
  if (layoutMode.value === 'horizontal') {
    const pct = ((e.clientX - rect.left) / Math.max(1, rect.width)) * 100
    splitRatio.value = Math.round(Math.min(75, Math.max(30, pct)))
  } else {
    const pct = ((e.clientY - rect.top) / Math.max(1, rect.height)) * 100
    splitRatio.value = Math.round(Math.min(70, Math.max(25, pct)))
  }
}

function stopSplitResize() {
  resizingSplit.value = false
}

function triggerUpload() {
  uploadInputRef.value?.click()
}

async function onUploadFile(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  uploading.value = true
  try {
    const form = new FormData()
    form.set('file', file, file.name)
    const created = await api.uploadSubtitleProject(form)
    await loadProjects()
    selectedId.value = created.id
    current.value = created
    store.notify(`已导入: ${created.name}`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '上传失败', 'error')
  } finally {
    uploading.value = false
    input.value = ''
  }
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
    store.notify(`已导入: ${created.name}`, 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '导入失败', 'error')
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
    await loadProjects()
    store.notify(
      target === 'source' ? '已提取内封字幕为原文' : '已提取内封字幕为译文',
      'success',
    )
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '提取失败', 'error')
  } finally {
    extractingTrack.value = null
  }
}

function selectBitmapTrackForOcr(track: EmbeddedSubtitleTrack) {
  showTools.value = true
  workMode.value = 'ocr'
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
    store.notify('已开始语音转写', 'info')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '启动转写失败', 'error')
  }
}

async function startOcr() {
  if (!current.value) return
  try {
    await api.startSubtitleOcr(current.value.id, ocrParams.value)
    current.value.status = 'preparing'
    current.value.progress = 2
    current.value.error_message = null
    store.notify('已开始字幕 OCR', 'info')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '启动 OCR 失败', 'error')
  }
}

async function cancelJob() {
  if (!current.value) return
  await api.cancelTranscribe(current.value.id)
  store.notify('已请求取消', 'info')
}

// Interactive ROI drag on video preview
function onRoiPointerDown(e: PointerEvent) {
  if (!roiStageEl.value || !roiEditMode.value) return
  const rect = roiStageEl.value.getBoundingClientRect()
  const x = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width))
  const y = Math.min(1, Math.max(0, (e.clientY - rect.top) / rect.height))
  draggingRoi.value = { startX: x, startY: y }
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
}

function onRoiPointerMove(e: PointerEvent) {
  if (!draggingRoi.value || !roiStageEl.value) return
  const rect = roiStageEl.value.getBoundingClientRect()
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

function onTimeUpdate() {
  if (mediaEl.value) {
    currentTimeMs.value = Math.round(mediaEl.value.currentTime * 1000)
  }
}

function seekTo(ms: number) {
  if (!mediaEl.value) return
  mediaEl.value.currentTime = ms / 1000
  void mediaEl.value.play()
}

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
  const start = last ? last.end_ms + 200 : 0
  current.value.segments.push({
    id: current.value.segments.length + 1,
    start_ms: start,
    end_ms: start + 2500,
    text: '',
    translation: null,
    speaker_id: null,
    words: [],
  })
  dirty.value = true
}

function removeCue(idx: number) {
  if (!current.value) return
  current.value.segments.splice(idx, 1)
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
    store.notify('字幕已保存', 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '保存失败', 'error')
  } finally {
    saving.value = false
  }
}

async function sendToTranslate() {
  if (!current.value) return
  if (!sendProvider.value) {
    store.notify('请先在「模型」中配置 LLM', 'error')
    return
  }
  try {
    if (dirty.value) await saveEdits()
    const created = await api.sendSubtitleToTranslate(current.value.id, {
      target_language: sendTargetLang.value,
      provider: sendProvider.value,
    })
    showSendDialog.value = false
    store.notify('已发送到翻译', 'success')
    await router.push({ path: '/translate', query: { project: created.id } })
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '发送失败', 'error')
  }
}

async function syncFromTranslate() {
  if (!current.value) return
  try {
    current.value = await api.syncSubtitleFromTranslate(current.value.id)
    dirty.value = false
    await loadProjects()
    store.notify('已同步译文', 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : '同步失败', 'error')
  }
}

async function removeProject(id: string) {
  await api.deleteSubtitleProject(id)
  projects.value = projects.value.filter((p) => p.id !== id)
  if (selectedId.value === id) {
    selectedId.value = projects.value[0]?.id ?? null
  }
  store.notify('已删除项目', 'info')
}
</script>

<template>
  <div class="flex flex-1 overflow-hidden">
    <!-- Hidden File Input (always mounted even when project list is collapsed) -->
    <input
      ref="uploadInputRef"
      type="file"
      accept="audio/*,video/*,.srt,.vtt,.ass,.ssa"
      class="hidden"
      :disabled="uploading"
      @change="onUploadFile"
    />

    <!-- Collapsible Project List -->
    <aside
      v-if="showProjectList"
      class="flex w-60 shrink-0 flex-col border-r border-border bg-card"
    >
      <div class="flex items-center justify-between gap-1.5 border-b border-border px-3 py-2.5">
        <h2 class="text-sm font-semibold">项目</h2>
        <div class="flex items-center gap-1">
          <Button size="xs" :loading="uploading" @click="triggerUpload">
            <Upload v-if="!uploading" class="size-3.5" />
            <span>{{ uploading ? '上传中' : '上传' }}</span>
          </Button>
          <Button
            v-if="desktopCapable"
            variant="outline"
            size="icon-xs"
            title="从本地路径导入"
            @click="importDesktopMedia"
          >
            <FolderOpen class="size-3.5" />
          </Button>
          <Button
            variant="ghost"
            size="icon-xs"
            title="收起项目列表"
            @click="showProjectList = false"
          >
            <PanelLeftClose class="size-3.5" />
          </Button>
        </div>
      </div>

      <div class="flex-1 space-y-1.5 overflow-y-auto p-2">
        <div v-if="projects.length === 0" class="p-6 text-center text-xs text-muted-foreground">
          暂无项目
        </div>
        <Card
          v-for="p in projects"
          :key="p.id"
          class="group cursor-pointer p-2.5 transition"
          :class="p.id === selectedId ? 'border-foreground/40 bg-accent/50' : 'hover:border-foreground/20'"
          @click="selectedId = p.id"
        >
          <div class="flex items-start justify-between gap-1.5">
            <div class="flex min-w-0 items-center gap-1.5">
              <FileAudio class="size-3.5 shrink-0 text-muted-foreground" />
              <span class="truncate text-xs font-medium">{{ p.name }}</span>
            </div>
            <Button
              variant="ghost"
              size="icon-xs"
              class="size-5 opacity-0 transition group-hover:opacity-100"
              @click.stop="removeProject(p.id)"
            >
              <Trash2 class="size-3 text-destructive" />
            </Button>
          </div>
          <div class="mt-1 flex items-center justify-between text-[11px] text-muted-foreground">
            <span>{{ p.segment_count }} 条 · {{ p.translated_count }} 译文</span>
            <Badge variant="secondary" class="px-1.5 py-0 text-[10px] uppercase">{{ p.status }}</Badge>
          </div>
        </Card>
      </div>
    </aside>

    <!-- Main Subtitle Workbench -->
    <section v-if="current" class="flex min-w-0 flex-1 flex-col overflow-hidden">
      <header class="space-y-2 border-b border-border bg-card px-4 py-2.5">
        <!-- Top Row: Title + View Controls + Primary Actions -->
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex min-w-0 items-center gap-2">
            <Button
              v-if="!showProjectList"
              variant="outline"
              size="icon-xs"
              title="展开项目列表"
              @click="showProjectList = true"
            >
              <PanelLeftOpen class="size-3.5" />
            </Button>
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <h1 class="truncate text-sm font-semibold tracking-tight">{{ current.name }}</h1>
                <span class="shrink-0 text-[11px] text-muted-foreground">
                  {{ current.segments.length }} 条
                  <template v-if="current.media?.duration_ms"> · {{ formatTimeMs(current.media.duration_ms) }}</template>
                </span>
              </div>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            <Button
              v-if="current.media"
              variant="outline"
              size="xs"
              :title="showTools ? '收起识别工具栏' : '展开识别工具栏'"
              @click="showTools = !showTools"
            >
              <ChevronUp v-if="showTools" class="size-3.5" />
              <ChevronDown v-else class="size-3.5" />
              <span>工具栏</span>
            </Button>

            <Button
              v-if="current.media"
              variant="outline"
              size="icon-xs"
              :title="layoutMode === 'horizontal' ? '切换上下分栏' : '切换左右分栏'"
              @click="toggleLayoutMode"
            >
              <Rows2 v-if="layoutMode === 'horizontal'" class="size-3.5" />
              <Columns2 v-else class="size-3.5" />
            </Button>

            <Button v-if="dirty" size="xs" :loading="saving" @click="saveEdits">
              <Save v-if="!saving" class="size-3.5" />
              <span>保存</span>
            </Button>

            <Button
              variant="secondary"
              size="xs"
              :disabled="current.segments.length === 0"
              @click="showSendDialog = true"
            >
              <Languages class="size-3.5" />
              <span>翻译</span>
            </Button>

            <Button
              v-if="current.linked_translate_project_id"
              variant="outline"
              size="xs"
              @click="syncFromTranslate"
            >
              <RefreshCw class="size-3.5" />
              <span>同步</span>
            </Button>

            <SubtitleExportBar
              :disabled="current.segments.length === 0"
              :build-url="(fmt, mode) => api.subtitleExportUrl(current!.id, fmt, mode)"
            />
          </div>
        </div>

        <!-- Collapsible Tools Area (Embedded Tracks + ASR/OCR Bar) -->
        <template v-if="current.media && showTools">
          <!-- Embedded Subtitle Tracks Bar -->
          <div
            v-if="embeddedTracks.length > 0"
            class="flex flex-wrap items-center gap-2 rounded-md border border-border bg-muted/30 px-2.5 py-1.5 text-xs"
          >
            <span class="flex items-center gap-1 font-medium text-muted-foreground">
              <FileText class="size-3.5" />
              <span>内封字幕</span>
            </span>
            <div
              v-for="track in embeddedTracks"
              :key="track.stream_index"
              class="flex items-center gap-1.5 rounded-md border border-border bg-background px-2 py-0.5"
            >
              <Badge :variant="track.kind === 'text' ? 'secondary' : 'outline'" class="text-[10px]">
                {{ track.kind === 'text' ? '文本' : '图形' }}
              </Badge>
              <span class="max-w-44 truncate text-[11px]">{{ trackLabel(track) }}</span>

              <template v-if="track.kind === 'text'">
                <Button
                  variant="secondary"
                  size="xs"
                  class="h-6 px-2 text-[11px]"
                  :loading="extractingTrack === track.stream_index"
                  @click="extractTextTrack(track, 'source')"
                >
                  提取原文
                </Button>
                <Button
                  variant="outline"
                  size="xs"
                  class="h-6 px-2 text-[11px]"
                  :loading="extractingTrack === track.stream_index"
                  @click="extractTextTrack(track, 'translation')"
                >
                  提取译文
                </Button>
              </template>
              <Button
                v-else
                variant="secondary"
                size="xs"
                class="h-6 px-2 text-[11px]"
                @click="selectBitmapTrackForOcr(track)"
              >
                <ScanText class="size-3" />
                <span>OCR</span>
              </Button>
            </div>
          </div>

          <!-- ASR / OCR Controls -->
          <div class="flex flex-wrap items-center gap-2 rounded-md border border-border bg-muted/40 p-2 text-xs">
            <Tabs :model-value="workMode" @update:model-value="workMode = $event as 'asr' | 'ocr'">
              <TabsList>
                <TabsTrigger value="asr">
                  <Captions class="size-3.5" />
                  <span>语音转写</span>
                </TabsTrigger>
                <TabsTrigger value="ocr">
                  <ScanText class="size-3.5" />
                  <span>字幕 OCR</span>
                </TabsTrigger>
              </TabsList>
            </Tabs>

            <!-- ASR Controls -->
            <template v-if="workMode === 'asr'">
              <Tabs
                :model-value="params.backend"
                @update:model-value="params.backend = $event as AsrBackendKind"
              >
                <TabsList>
                  <TabsTrigger value="local">
                    <Cpu class="size-3.5" />
                    <span>本地</span>
                  </TabsTrigger>
                  <TabsTrigger value="cloud">
                    <Cloud class="size-3.5" />
                    <span>远程</span>
                  </TabsTrigger>
                </TabsList>
              </Tabs>

              <Select v-if="params.backend === 'cloud'" v-model="params.asr_provider">
                <SelectTrigger size="sm" class="w-40">
                  <SelectValue placeholder="远程 ASR" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="name in asrProviderNames" :key="name" :value="name">
                    {{ name }}
                  </SelectItem>
                </SelectContent>
              </Select>

              <Select v-else v-model="params.local_model">
                <SelectTrigger size="sm" class="w-44">
                  <SelectValue placeholder="本地模型" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="m in localAsrModels" :key="m.id" :value="m.id">
                    {{ m.id }}{{ m.downloaded ? ' ✓' : '' }}
                  </SelectItem>
                </SelectContent>
              </Select>

              <Select v-model="params.language">
                <SelectTrigger size="sm" class="w-28">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="l in asrLanguages" :key="l.value" :value="l.value">
                    {{ l.label }}
                  </SelectItem>
                </SelectContent>
              </Select>

              <div v-if="params.backend === 'local'" class="flex items-center gap-3 px-1">
                <label class="flex cursor-pointer items-center gap-1.5">
                  <Switch v-model="params.enable_diarize" />
                  <span>说话人</span>
                </label>
                <label class="flex cursor-pointer items-center gap-1.5">
                  <Switch v-model="params.enable_vad" />
                  <span>VAD</span>
                </label>
              </div>

              <div class="ml-auto flex items-center gap-2">
                <Button v-if="!isRunning" size="sm" @click="startTranscribe">
                  <Play class="size-3.5" />
                  <span>开始转写</span>
                </Button>
                <Button v-else variant="destructive" size="sm" @click="cancelJob">
                  <Square class="size-3.5" />
                  <span>停止</span>
                </Button>
              </div>
            </template>

            <!-- OCR Controls -->
            <template v-else>
              <Select
                :model-value="ocrParams.mode"
                @update:model-value="ocrParams.mode = $event as OcrMode"
              >
                <SelectTrigger size="sm" class="w-36">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="hardsub">画面硬字幕</SelectItem>
                  <SelectItem value="bitmap_track" :disabled="bitmapTracks.length === 0">
                    内封图形字幕 ({{ bitmapTracks.length }})
                  </SelectItem>
                </SelectContent>
              </Select>

              <Select
                v-if="ocrParams.mode === 'bitmap_track' && bitmapTracks.length > 0"
                :model-value="String(ocrParams.stream_index ?? bitmapTracks[0].stream_index)"
                @update:model-value="ocrParams.stream_index = Number($event)"
              >
                <SelectTrigger size="sm" class="w-40">
                  <SelectValue placeholder="图形字幕轨" />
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

              <Tabs
                :model-value="ocrParams.backend"
                @update:model-value="ocrParams.backend = $event as OcrBackendKind"
              >
                <TabsList>
                  <TabsTrigger value="local">
                    <Cpu class="size-3.5" />
                    <span>本地 OCR</span>
                  </TabsTrigger>
                  <TabsTrigger value="remote">
                    <Cloud class="size-3.5" />
                    <span>远程视觉</span>
                  </TabsTrigger>
                </TabsList>
              </Tabs>

              <Select v-if="ocrParams.backend === 'local'" v-model="ocrParams.local_model">
                <SelectTrigger size="sm" class="w-48">
                  <SelectValue placeholder="OCR 语言模型" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="m in localOcrModels" :key="m.id" :value="m.id">
                    {{ ocrModelLabels[m.id] ?? m.id }}{{ m.downloaded ? ' ✓' : '' }}
                  </SelectItem>
                </SelectContent>
              </Select>

              <Select v-else v-model="ocrParams.llm_provider">
                <SelectTrigger size="sm" class="w-48">
                  <SelectValue placeholder="视觉模型" />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem v-for="name in ocrLlmProviderNames" :key="name" :value="name">
                    {{ name }}
                  </SelectItem>
                </SelectContent>
              </Select>

              <Select
                :model-value="ocrParams.target"
                @update:model-value="ocrParams.target = $event as SubtitleWriteTarget"
              >
                <SelectTrigger size="sm" class="w-24">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="source">写入原文</SelectItem>
                  <SelectItem value="translation">写入译文</SelectItem>
                </SelectContent>
              </Select>

              <Select
                v-if="ocrParams.mode === 'hardsub'"
                :model-value="String(ocrParams.fps)"
                @update:model-value="ocrParams.fps = Number($event)"
              >
                <SelectTrigger size="sm" class="w-24">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="1">1 fps</SelectItem>
                  <SelectItem value="2">2 fps</SelectItem>
                  <SelectItem value="3">3 fps</SelectItem>
                </SelectContent>
              </Select>

              <div class="ml-auto flex items-center gap-2">
                <Button v-if="!isRunning" size="sm" @click="startOcr">
                  <ScanText class="size-3.5" />
                  <span>开始 OCR</span>
                </Button>
                <Button v-else variant="destructive" size="sm" @click="cancelJob">
                  <Square class="size-3.5" />
                  <span>停止</span>
                </Button>
              </div>
            </template>
          </div>
        </template>

        <!-- Progress Bar -->
        <div v-if="isRunning" class="space-y-1">
          <div class="flex items-center justify-between text-xs text-muted-foreground">
            <span>{{ current.stage_label || '处理中...' }}</span>
            <span class="font-mono">{{ current.progress }}%</span>
          </div>
          <Progress :model-value="current.progress" />
        </div>

        <div
          v-if="current.status === 'failed' && current.error_message"
          class="rounded-md border border-destructive/30 bg-destructive/10 px-3 py-1.5 text-xs text-destructive"
        >
          {{ current.error_message }}
        </div>
      </header>

      <!-- Resizable Split Workspace: Large Video Stage + Subtitle Editor -->
      <div
        ref="workspaceRef"
        class="flex min-h-0 flex-1 overflow-hidden p-3"
        :class="layoutMode === 'horizontal' ? 'flex-row' : 'flex-col'"
      >
        <!-- Media Preview Pane -->
        <div
          v-if="current.media"
          class="flex min-h-0 min-w-0 shrink-0 flex-col gap-2"
          :style="mediaPaneStyle"
        >
          <Card class="flex min-h-0 flex-1 flex-col overflow-hidden bg-black">
            <!-- Video / Audio Stage -->
            <div class="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-black">
              <div
                v-if="current.media.has_video"
                class="relative flex max-h-full max-w-full items-center justify-center"
              >
                <video
                  ref="mediaEl"
                  :src="api.subtitleMediaUrl(current.id)"
                  controls
                  class="max-h-full max-w-full object-contain"
                  @timeupdate="onTimeUpdate"
                />

                <!-- Live Subtitle Preview Overlay -->
                <div
                  v-if="showVideoSubtitleOverlay && !roiEditMode && activeSegment"
                  class="pointer-events-none absolute inset-x-4 bottom-12 flex flex-col items-center gap-0.5 text-center"
                >
                  <span
                    v-if="activeSegment.text"
                    class="max-w-[92%] rounded bg-black/75 px-2.5 py-0.5 text-sm leading-snug font-medium text-white shadow"
                  >
                    {{ activeSegment.text }}
                  </span>
                  <span
                    v-if="activeSegment.translation"
                    class="max-w-[92%] rounded bg-black/75 px-2.5 py-0.5 text-xs leading-snug text-amber-200 shadow"
                  >
                    {{ activeSegment.translation }}
                  </span>
                </div>

                <!-- Interactive Hardsub ROI Crop Box -->
                <div
                  v-if="showRoiOverlay"
                  ref="roiStageEl"
                  class="absolute inset-0 select-none"
                  :class="roiEditMode ? 'pointer-events-auto cursor-crosshair' : 'pointer-events-none'"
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

              <audio
                v-else
                ref="mediaEl"
                :src="api.subtitleMediaUrl(current.id)"
                controls
                class="w-full max-w-lg p-4"
                @timeupdate="onTimeUpdate"
              />
            </div>

            <!-- Compact Player Footer Bar (Subtitle Overlay Toggle + ROI Controls) -->
            <div class="flex flex-wrap items-center justify-between gap-2 border-t border-border bg-card px-3 py-1.5 text-xs">
              <div class="flex items-center gap-2">
                <Button
                  v-if="current.media.has_video"
                  variant="ghost"
                  size="xs"
                  class="h-6 px-2 text-[11px]"
                  @click="showVideoSubtitleOverlay = !showVideoSubtitleOverlay"
                >
                  <Eye v-if="showVideoSubtitleOverlay" class="size-3.5" />
                  <EyeOff v-else class="size-3.5" />
                  <span>画面字幕预览</span>
                </Button>
                <span class="font-mono text-[11px] text-muted-foreground">
                  {{ formatTimeMs(currentTimeMs) }}
                </span>
              </div>

              <div v-if="showRoiOverlay" class="flex flex-wrap items-center gap-1.5">
                <span class="flex items-center gap-1 font-mono text-[10px] text-muted-foreground">
                  <Crop class="size-3" />
                  {{ Math.round(ocrParams.roi.x * 100) }}%,{{ Math.round(ocrParams.roi.y * 100) }}%
                  {{ Math.round(ocrParams.roi.width * 100) }}×{{ Math.round(ocrParams.roi.height * 100) }}%
                </span>
                <Button
                  :variant="roiEditMode ? 'default' : 'secondary'"
                  size="xs"
                  class="h-6 px-2 text-[11px]"
                  @click="roiEditMode = !roiEditMode"
                >
                  {{ roiEditMode ? '完成框选' : '框选区域' }}
                </Button>
                <Button variant="outline" size="xs" class="h-6 px-2 text-[11px]" @click="applyRoiPreset('bottom')">
                  底部
                </Button>
                <Button variant="outline" size="xs" class="h-6 px-2 text-[11px]" @click="applyRoiPreset('top')">
                  顶部
                </Button>
                <Button variant="outline" size="xs" class="h-6 px-2 text-[11px]" @click="applyRoiPreset('full')">
                  全屏
                </Button>
              </div>
            </div>
          </Card>

          <!-- Compact Speakers Strip -->
          <Card v-if="current.speakers.length > 0" class="flex flex-wrap items-center gap-2 p-2">
            <span class="text-[11px] font-medium text-muted-foreground">说话人</span>
            <div v-for="sp in current.speakers" :key="sp.id" class="flex items-center gap-1.5">
              <span class="size-2.5 shrink-0 rounded-full" :style="{ backgroundColor: sp.color }" />
              <Input
                :model-value="sp.name"
                class="h-6 w-28 px-2 text-[11px]"
                @update:model-value="sp.name = $event; dirty = true"
              />
            </div>
          </Card>
        </div>

        <!-- Draggable Split Resizer -->
        <div
          v-if="current.media"
          class="group flex shrink-0 items-center justify-center select-none"
          :class="
            layoutMode === 'horizontal'
              ? 'w-3 cursor-col-resize'
              : 'h-3 cursor-row-resize'
          "
          title="拖拽调整大小"
          @pointerdown="onSplitPointerDown"
          @pointermove="onSplitPointerMove"
          @pointerup="stopSplitResize"
          @pointercancel="stopSplitResize"
        >
          <div
            class="rounded-full bg-border transition group-hover:bg-foreground/40"
            :class="layoutMode === 'horizontal' ? 'h-12 w-1' : 'h-1 w-12'"
          />
        </div>

        <!-- Subtitle Cue Editor Pane -->
        <Card class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
          <div class="flex items-center justify-between border-b border-border px-3.5 py-2 text-xs">
            <span class="font-medium text-muted-foreground">字幕 ({{ current.segments.length }})</span>
            <Button variant="outline" size="xs" @click="addCue">
              <Plus class="size-3" />
              <span>新增</span>
            </Button>
          </div>

          <div class="flex-1 divide-y divide-border overflow-y-auto">
            <div v-if="current.segments.length === 0" class="p-10 text-center text-xs text-muted-foreground">
              暂无字幕
            </div>

            <div
              v-for="(seg, idx) in current.segments"
              :key="seg.id"
              class="space-y-1.5 p-2.5 transition"
              :class="activeSegment?.id === seg.id ? 'bg-accent/60' : ''"
            >
              <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
                <Button variant="secondary" size="xs" class="h-6 px-2 font-mono text-[11px]" @click="seekTo(seg.start_ms)">
                  #{{ idx + 1 }} ▶
                </Button>
                <Input
                  :model-value="formatTimeMs(seg.start_ms)"
                  class="h-6 w-22 px-1.5 font-mono text-[11px]"
                  @change="updateCueTime(seg, 'start_ms', ($event.target as HTMLInputElement).value)"
                />
                <span class="text-muted-foreground">→</span>
                <Input
                  :model-value="formatTimeMs(seg.end_ms)"
                  class="h-6 w-22 px-1.5 font-mono text-[11px]"
                  @change="updateCueTime(seg, 'end_ms', ($event.target as HTMLInputElement).value)"
                />
                <Select
                  v-if="current.speakers.length > 0"
                  :model-value="seg.speaker_id ?? '__none__'"
                  @update:model-value="setSpeaker(seg, $event)"
                >
                  <SelectTrigger size="sm" class="h-6 w-28 text-[11px]">
                    <SelectValue placeholder="说话人" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="__none__">无说话人</SelectItem>
                    <SelectItem v-for="sp in current.speakers" :key="sp.id" :value="sp.id">
                      {{ sp.name }}
                    </SelectItem>
                  </SelectContent>
                </Select>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  class="ml-auto size-6"
                  @click="removeCue(idx)"
                >
                  <Trash2 class="size-3.5 text-destructive" />
                </Button>
              </div>

              <div
                class="grid gap-1.5"
                :class="layoutMode === 'vertical' ? 'md:grid-cols-2' : 'grid-cols-1'"
              >
                <Textarea
                  :model-value="seg.text"
                  rows="2"
                  placeholder="原文"
                  class="min-h-12 py-1.5 text-xs"
                  @update:model-value="seg.text = $event; dirty = true"
                />
                <Textarea
                  :model-value="seg.translation ?? ''"
                  rows="1"
                  placeholder="译文"
                  class="min-h-9 py-1.5 text-xs"
                  @update:model-value="seg.translation = $event || null; dirty = true"
                />
              </div>
            </div>
          </div>
        </Card>
      </div>
    </section>

    <section v-else class="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground">
      <Button
        v-if="!showProjectList"
        variant="outline"
        size="sm"
        @click="showProjectList = true"
      >
        <PanelLeftOpen class="size-4" />
        <span>展开项目列表</span>
      </Button>
      <Captions class="size-10 opacity-40" />
      <p class="text-sm">选择或上传项目</p>
    </section>

    <!-- Send to Translate Dialog -->
    <Dialog v-model:open="showSendDialog" title="发送到翻译">
      <div class="space-y-4">
        <div class="space-y-1.5">
          <Label>目标语言</Label>
          <Select v-model="sendTargetLang">
            <SelectTrigger>
              <SelectValue placeholder="选择目标语言" />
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
              <SelectValue placeholder="选择 LLM" />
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
        <Button variant="outline" size="sm" @click="showSendDialog = false">取消</Button>
        <Button size="sm" @click="sendToTranslate">确认</Button>
      </div>
    </Dialog>
  </div>
</template>
