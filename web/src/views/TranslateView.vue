<script setup lang="ts">
import {
  Check,
  FileText,
  FolderOpen,
  PanelLeftClose,
  PanelLeftOpen,
  Pause,
  Play,
  Plus,
  RotateCcw,
  Save,
  Search,
  Subtitles,
  Trash2,
  Upload,
} from 'lucide-vue-next'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import SubtitleExportBar from '@/components/SubtitleExportBar.vue'
import {
  Badge,
  Button,
  Card,
  ConfirmDialog,
  Dialog,
  Input,
  Label,
  Progress,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Tabs,
  TabsList,
  TabsTrigger,
  Textarea,
} from '@/components/ui'
import { api, formatTimeMs, sseHub } from '@/lib/api'
import { isTauriDesktop, pickLocalFile, pickLocalFolder } from '@/lib/desktop'
import { useSystemStore } from '@/stores/system'
import type { TranslateItemView, TranslateProjectSummary } from '@/types/api'

const store = useSystemStore()
const route = useRoute()
const { t } = useI18n()

const projects = ref<TranslateProjectSummary[]>([])
const showProjectList = computed({
  get: () => !store.preferences.translate_sidebar_collapsed,
  set: (visible: boolean) => {
    void store.savePreferences({ translate_sidebar_collapsed: !visible })
  },
})
const selectedId = ref<string | null>(null)
const items = ref<TranslateItemView[]>([])
const totalItems = ref(0)
const statusFilter = ref<string>('all')
const fileFilter = ref<string>('')
const searchQuery = ref('')
const offset = ref(0)
const limit = 100
const uploadProgress = ref(0)
const isDraggingDropzone = ref(false)
const pendingDeleteProject = ref<TranslateProjectSummary | null>(null)
const deletingProject = ref(false)

const editingKey = ref<string | null>(null)
const editingDraft = ref('')

// New project dialog
const showNewDialog = ref(false)
const newName = ref('')
const newSourceLang = ref('en')
const newTargetLang = ref('zh-Hans')
const newProvider = ref('')
const newTaskLimit = ref('4')
const newRetryLimit = ref(3)
const uploadFiles = ref<File[]>([])
const fileInputRef = ref<HTMLInputElement | null>(null)
const creating = ref(false)

const selectedProject = computed(
  () => projects.value.find((p) => p.id === selectedId.value) ?? null,
)

const hasSpeakers = computed(() => items.value.some((i) => !!i.speaker))

const progressPct = computed(() => {
  const p = selectedProject.value
  if (!p || p.counts.total === 0) return 0
  return Math.round(((p.counts.success + p.counts.failure) / p.counts.total) * 100)
})

const providerNames = computed(() => Object.keys(store.llmProviders))
const desktopCapable = computed(() => isTauriDesktop() && !!store.info?.capabilities.desktop_native_fs)

let unsubSse: (() => void) | null = null
let unsubSseStatus: (() => void) | null = null
let itemReloadTimer: number | null = null

async function loadProjects() {
  projects.value = await api.listTranslateProjects()
  const qId = typeof route.query.project === 'string' ? route.query.project : null
  if (qId && projects.value.some((p) => p.id === qId)) {
    selectedId.value = qId
  } else if (!selectedId.value && projects.value.length > 0) {
    selectedId.value = projects.value[0].id
  }
}

async function loadItems() {
  if (!selectedId.value) {
    items.value = []
    totalItems.value = 0
    return
  }
  const page = await api.queryTranslateItems(selectedId.value, {
    status: statusFilter.value === 'all' ? undefined : statusFilter.value,
    file: fileFilter.value || undefined,
    q: searchQuery.value.trim() || undefined,
    offset: offset.value,
    limit,
  })
  items.value = page.items
  totalItems.value = page.total
}

function scheduleReloadItems() {
  if (itemReloadTimer != null) return
  itemReloadTimer = window.setTimeout(() => {
    itemReloadTimer = null
    void loadItems()
  }, 450)
}

onMounted(async () => {
  newProvider.value = store.preferences.default_llm_provider || providerNames.value[0] || ''
  await loadProjects()
  await loadItems()

  unsubSse = sseHub.subscribe((ev) => {
    if (ev.topic !== 'translate') return
    if (ev.kind === 'progress' && ev.payload.summary) {
      const sum = ev.payload.summary as TranslateProjectSummary
      const idx = projects.value.findIndex((p) => p.id === sum.id)
      if (idx >= 0) {
        projects.value[idx] = sum
      } else {
        projects.value.unshift(sum)
      }
      if (sum.id === selectedId.value) {
        scheduleReloadItems()
      }
    } else if (ev.kind === 'error') {
      store.notify(String(ev.payload.message ?? t('toast.translateTaskError')), 'error')
    }
  })
  unsubSseStatus = sseHub.onStatus((connected, reconnected) => {
    if (connected && reconnected) {
      void loadProjects()
      void loadItems()
    }
  })
})

onUnmounted(() => {
  unsubSse?.()
  unsubSseStatus?.()
  if (itemReloadTimer != null) window.clearTimeout(itemReloadTimer)
})

watch(selectedId, () => {
  fileFilter.value = ''
  offset.value = 0
})

watch([selectedId, statusFilter, fileFilter, offset], () => {
  void loadItems()
})

function onSearchSubmit() {
  offset.value = 0
  void loadItems()
}

function triggerFilePick() {
  fileInputRef.value?.click()
}

function applyPickedFiles(files: File[]) {
  uploadFiles.value = files
  if (!newName.value && uploadFiles.value.length === 1) {
    newName.value = uploadFiles.value[0].name.replace(/\.[^.]+$/, '')
  }
}

function onFileInputChange(e: Event) {
  const input = e.target as HTMLInputElement
  applyPickedFiles(input.files ? Array.from(input.files) : [])
}

function onDropFiles(e: DragEvent) {
  isDraggingDropzone.value = false
  const files = e.dataTransfer?.files ? Array.from(e.dataTransfer.files) : []
  if (files.length > 0) {
    applyPickedFiles(files)
  }
}

async function submitUploadProject() {
  if (uploadFiles.value.length === 0) {
    store.notify(t('toast.pickTranslateFilesFirst'), 'error')
    return
  }
  creating.value = true
  uploadProgress.value = 0
  try {
    const form = new FormData()
    form.set('name', newName.value.trim())
    form.set('source_language', newSourceLang.value)
    form.set('target_language', newTargetLang.value)
    form.set('provider', newProvider.value)
    form.set('task_limit', String(Math.max(1, Number(newTaskLimit.value) || 4)))
    form.set('retry_limit', String(newRetryLimit.value))
    for (const f of uploadFiles.value) {
      form.append('files', f, f.name)
    }
    const created = await api.uploadTranslateProject(form, (pct) => {
      uploadProgress.value = pct
    })
    projects.value.unshift(created)
    selectedId.value = created.id
    showNewDialog.value = false
    uploadFiles.value = []
    newName.value = ''
    store.notify(t('toast.translateProjectCreated', { name: created.name }), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.createProjectFailed'), 'error')
  } finally {
    creating.value = false
    uploadProgress.value = 0
  }
}

async function importFromDesktop(folder: boolean) {
  const chosen = folder
    ? await pickLocalFolder()
    : await pickLocalFile(['txt', 'srt', 'vtt', 'ass', 'ssa', 'md'])
  if (!chosen) return
  creating.value = true
  try {
    const created = await api.importTranslateLocalPath({
      path: chosen,
      name: newName.value.trim() || undefined,
      source_language: newSourceLang.value,
      target_language: newTargetLang.value,
      config: {
        provider: newProvider.value,
        task_limit: Math.max(1, Number(newTaskLimit.value) || 4),
        retry_limit: newRetryLimit.value,
        task_timeout_ms: 120_000,
      },
    })
    projects.value.unshift(created)
    selectedId.value = created.id
    showNewDialog.value = false
    newName.value = ''
    store.notify(t('toast.localImportCreated', { name: created.name }), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.localImportFailed'), 'error')
  } finally {
    creating.value = false
  }
}

async function startSelected() {
  if (!selectedProject.value) return
  try {
    const updated = await api.startTranslate(selectedProject.value.id)
    const idx = projects.value.findIndex((p) => p.id === updated.id)
    if (idx >= 0) projects.value[idx] = updated
    store.notify(t('toast.translateStarted'), 'success')
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.startFailed'), 'error')
  }
}

async function pauseSelected() {
  if (!selectedProject.value) return
  await api.pauseTranslate(selectedProject.value.id)
  store.notify(t('toast.translatePausing'), 'info')
}

async function retryFailedSelected() {
  if (!selectedProject.value) return
  const res = await api.retryFailedTranslate(selectedProject.value.id)
  store.notify(t('toast.requeuedFailed', { n: res.requeued }), 'success')
  await loadItems()
}

async function changeProjectProvider(provider: string) {
  if (!selectedProject.value) return
  try {
    const updated = await api.updateTranslateConfig(selectedProject.value.id, {
      config: { ...selectedProject.value.config, provider },
    })
    const idx = projects.value.findIndex((p) => p.id === updated.id)
    if (idx >= 0) projects.value[idx] = updated
  } catch (err) {
    store.notify(err instanceof Error ? err.message : t('toast.updateConfigFailed'), 'error')
  }
}

async function confirmRemoveProject() {
  const target = pendingDeleteProject.value
  if (!target) return
  deletingProject.value = true
  try {
    await api.deleteTranslateProject(target.id)
    projects.value = projects.value.filter((p) => p.id !== target.id)
    if (selectedId.value === target.id) {
      selectedId.value = projects.value[0]?.id ?? null
    }
    pendingDeleteProject.value = null
    store.notify(t('toast.translateProjectDeleted'), 'info')
  } finally {
    deletingProject.value = false
  }
}

function startEdit(item: TranslateItemView) {
  editingKey.value = `${item.file}:${item.line}`
  editingDraft.value = item.target ?? ''
}

async function saveEdit(item: TranslateItemView) {
  if (!selectedId.value) return
  await api.updateTranslateItem(selectedId.value, item.file, item.line, editingDraft.value)
  item.target = editingDraft.value
  item.status = 'success'
  editingKey.value = null
  store.notify(t('toast.translationSaved'), 'success')
}

function badgeVariantFor(
  status: string,
): 'success' | 'destructive' | 'warning' | 'secondary' {
  switch (status) {
    case 'success':
    case 'completed':
      return 'success'
    case 'failure':
      return 'destructive'
    case 'translating':
    case 'running':
      return 'warning'
    default:
      return 'secondary'
  }
}
</script>

<template>
  <div class="flex flex-1 overflow-hidden">
    <!-- Left Project Sidebar -->
    <aside
      v-if="showProjectList"
      class="flex w-60 shrink-0 flex-col border-r border-border bg-card"
    >
      <div class="flex items-center justify-between border-b border-border px-3.5 py-2.5">
        <h2 class="text-sm font-semibold">{{ t('translate.projects') }}</h2>
        <div class="flex items-center gap-1">
          <Button size="xs" @click="showNewDialog = true">
            <Plus class="size-3.5" />
            <span>{{ t('common.new') }}</span>
          </Button>
          <Button
            variant="ghost"
            size="icon-xs"
            :title="t('translate.collapseProjects')"
            @click="showProjectList = false"
          >
            <PanelLeftClose class="size-3.5" />
          </Button>
        </div>
      </div>

      <div class="flex-1 space-y-2 overflow-y-auto p-2.5">
        <div v-if="projects.length === 0" class="p-6 text-center text-xs text-muted-foreground">
          {{ t('translate.emptyProjects') }}
        </div>
        <Card
          v-for="p in projects"
          :key="p.id"
          class="group cursor-pointer p-3 transition"
          :class="p.id === selectedId ? 'border-foreground/40 bg-accent/50' : 'hover:border-foreground/20'"
          @click="selectedId = p.id; offset = 0; fileFilter = ''"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="flex min-w-0 items-center gap-1.5">
              <Subtitles v-if="p.kind === 'subtitle'" class="size-4 shrink-0 text-muted-foreground" />
              <FileText v-else class="size-4 shrink-0 text-muted-foreground" />
              <span class="truncate text-sm font-medium">{{ p.name }}</span>
            </div>
            <Button
              variant="ghost"
              size="icon-xs"
              class="size-6 opacity-0 transition group-hover:opacity-100"
              @click.stop="pendingDeleteProject = p"
            >
              <Trash2 class="size-3.5 text-destructive" />
            </Button>
          </div>
          <div class="mt-2 flex items-center justify-between text-[11px] text-muted-foreground">
            <span>{{ p.source_language }} → {{ p.target_language }}</span>
            <span>{{ p.counts.success }}/{{ p.counts.total }}</span>
          </div>
          <Progress
            class="mt-1.5 h-1"
            :model-value="p.counts.total ? Math.round((p.counts.success / p.counts.total) * 100) : 0"
          />
        </Card>
      </div>
    </aside>

    <!-- Main Workbench -->
    <section v-if="selectedProject" class="flex min-w-0 flex-1 flex-col overflow-hidden">
      <header class="space-y-3 border-b border-border bg-card px-5 py-3">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex min-w-0 items-center gap-2">
            <Button
              v-if="!showProjectList"
              variant="outline"
              size="icon-xs"
              :title="t('translate.expandProjects')"
              @click="showProjectList = true"
            >
              <PanelLeftOpen class="size-3.5" />
            </Button>
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <h1 class="truncate text-base font-semibold tracking-tight">{{ selectedProject.name }}</h1>
                <Badge variant="outline" class="text-[10px]">
                  {{ t(`projectKind.${selectedProject.kind}`) }}
                </Badge>
                <Badge :variant="badgeVariantFor(selectedProject.run_status)" class="text-[10px]">
                  {{ t(`status.${selectedProject.run_status}`) }}
                </Badge>
              </div>
              <p class="mt-0.5 text-xs text-muted-foreground">
                {{
                  t('translate.statsSummary', {
                    src: selectedProject.source_language,
                    tgt: selectedProject.target_language,
                    ok: selectedProject.counts.success,
                    fail: selectedProject.counts.failure,
                    wait: selectedProject.counts.waiting,
                    tokens: selectedProject.token_usage.input + selectedProject.token_usage.output,
                  })
                }}
              </p>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <Select
              :model-value="selectedProject.config.provider || undefined"
              @update:model-value="changeProjectProvider"
            >
              <SelectTrigger size="sm" class="w-40">
                <SelectValue :placeholder="t('translate.selectLlm')" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="name in providerNames" :key="name" :value="name">
                  {{ name }}
                </SelectItem>
              </SelectContent>
            </Select>

            <Button v-if="selectedProject.run_status !== 'running'" size="sm" @click="startSelected">
              <Play class="size-3.5" />
              <span>{{ t('translate.start') }}</span>
            </Button>
            <Button v-else size="sm" variant="secondary" @click="pauseSelected">
              <Pause class="size-3.5" />
              <span>{{ t('translate.pause') }}</span>
            </Button>

            <Button
              v-if="selectedProject.counts.failure > 0"
              size="sm"
              variant="outline"
              class="text-destructive"
              @click="retryFailedSelected"
            >
              <RotateCcw class="size-3.5" />
              <span>{{ t('translate.retryFailed', { n: selectedProject.counts.failure }) }}</span>
            </Button>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex flex-wrap items-center gap-2">
            <Tabs
              :model-value="statusFilter"
              @update:model-value="statusFilter = $event; offset = 0"
            >
              <TabsList>
                <TabsTrigger v-for="st in ['all', 'success', 'failure', 'translating', 'waiting']" :key="st" :value="st">
                  {{ t(`status.${st}`) }}
                </TabsTrigger>
              </TabsList>
            </Tabs>

            <Select
              v-if="selectedProject.files.length > 1"
              :model-value="fileFilter || '__all__'"
              @update:model-value="fileFilter = $event === '__all__' ? '' : $event; offset = 0"
            >
              <SelectTrigger size="sm" class="h-8 w-40 text-xs">
                <SelectValue :placeholder="t('translate.allFiles')" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="__all__">{{ t('translate.allFiles') }}</SelectItem>
                <SelectItem v-for="f in selectedProject.files" :key="f" :value="f">
                  {{ f }}
                </SelectItem>
              </SelectContent>
            </Select>

            <form class="relative" @submit.prevent="onSearchSubmit">
              <Search class="pointer-events-none absolute top-2 left-2.5 size-3.5 text-muted-foreground" />
              <Input
                v-model="searchQuery"
                :placeholder="t('translate.searchPlaceholder')"
                class="h-8 w-52 pl-8 text-xs"
              />
            </form>
          </div>

          <SubtitleExportBar
            :is-text-only="selectedProject.kind === 'text'"
            :build-url="(fmt, mode) => api.translateExportUrl(selectedProject!.id, fmt, mode)"
          />
        </div>

        <Progress :model-value="progressPct" />
      </header>

      <!-- Items Table -->
      <div class="flex-1 overflow-y-auto p-4">
        <Card class="overflow-hidden">
          <table class="w-full table-fixed text-left text-xs">
            <thead class="border-b border-border bg-muted/50 text-muted-foreground">
              <tr>
                <th class="w-24 px-3 py-2.5 font-medium">{{ t('translate.colLineTime') }}</th>
                <th class="w-20 px-3 py-2.5 font-medium">{{ t('translate.colStatus') }}</th>
                <th v-if="hasSpeakers" class="w-28 px-3 py-2.5 font-medium">{{ t('subtitle.colSpeaker') }}</th>
                <th class="px-3 py-2.5 font-medium">{{ t('translate.colSource') }}</th>
                <th class="px-3 py-2.5 font-medium">{{ t('translate.colTarget') }}</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-border">
              <tr v-for="item in items" :key="`${item.file}:${item.line}`" class="align-top hover:bg-muted/30">
                <td class="px-3 py-2.5 font-mono text-[11px] text-muted-foreground">
                  <div>#{{ item.line }}</div>
                  <div v-if="item.start_ms != null" class="mt-0.5 text-[10px] opacity-75">
                    {{ formatTimeMs(item.start_ms) }}
                  </div>
                </td>
                <td class="px-3 py-2.5">
                  <Badge :variant="badgeVariantFor(item.status)" class="text-[10px]">
                    {{ t(`status.${item.status}`) }}
                  </Badge>
                </td>
                <td v-if="hasSpeakers" class="px-3 py-2.5">
                  <Badge v-if="item.speaker" variant="secondary" class="max-w-full truncate text-[10px]" :title="item.speaker">
                    {{ item.speaker }}
                  </Badge>
                  <span v-else class="text-muted-foreground/50">—</span>
                </td>
                <td class="px-3 py-2.5 break-words whitespace-pre-wrap">
                  {{ item.source }}
                </td>
                <td class="px-3 py-2.5">
                  <div v-if="editingKey === `${item.file}:${item.line}`" class="flex items-start gap-1.5">
                    <Textarea v-model="editingDraft" rows="2" class="min-h-14 text-xs" />
                    <Button size="icon-sm" @click="saveEdit(item)">
                      <Save class="size-3.5" />
                    </Button>
                  </div>
                  <div
                    v-else
                    class="min-h-6 cursor-pointer rounded-md px-1.5 py-1 break-words whitespace-pre-wrap transition hover:bg-accent"
                    @click="startEdit(item)"
                  >
                    <span v-if="item.target">{{ item.target }}</span>
                    <span v-else-if="item.reason" class="text-destructive">{{ t('common.error') }}: {{ item.reason }}</span>
                    <span v-else class="italic text-muted-foreground">—</span>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
        </Card>

        <!-- Pagination -->
        <div v-if="totalItems > limit" class="mt-3 flex items-center justify-between text-xs text-muted-foreground">
          <span>
            {{
              t('translate.pagination', {
                from: offset + 1,
                to: Math.min(offset + limit, totalItems),
                total: totalItems,
              })
            }}
          </span>
          <div class="flex gap-2">
            <Button
              variant="outline"
              size="xs"
              :disabled="offset === 0"
              @click="offset = Math.max(0, offset - limit)"
            >
              {{ t('common.prevPage') }}
            </Button>
            <Button
              variant="outline"
              size="xs"
              :disabled="offset + limit >= totalItems"
              @click="offset += limit"
            >
              {{ t('common.nextPage') }}
            </Button>
          </div>
        </div>
      </div>
    </section>

    <section v-else class="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground">
      <FileText class="size-10 opacity-40" />
      <p class="text-sm">{{ t('translate.selectOrCreate') }}</p>
    </section>

    <!-- New Project Dialog -->
    <Dialog v-model:open="showNewDialog" :title="t('translate.newDialogTitle')">
      <div class="space-y-4">
        <div class="space-y-1.5">
          <Label>{{ t('common.name') }}</Label>
          <Input v-model="newName" :placeholder="t('translate.namePlaceholder')" />
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div class="space-y-1.5">
            <Label>{{ t('translate.sourceLang') }}</Label>
            <Select v-model="newSourceLang">
              <SelectTrigger>
                <SelectValue :placeholder="t('translate.sourceLang')" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="l in store.languages" :key="l.code" :value="l.code">
                  {{ l.name }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
          <div class="space-y-1.5">
            <Label>{{ t('translate.targetLang') }}</Label>
            <Select v-model="newTargetLang">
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
        </div>

        <div class="grid grid-cols-3 gap-3">
          <div class="col-span-2 space-y-1.5">
            <Label>LLM</Label>
            <Select v-model="newProvider">
              <SelectTrigger>
                <SelectValue :placeholder="t('translate.selectLlm')" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="name in providerNames" :key="name" :value="name">
                  {{ name }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
          <div class="space-y-1.5">
            <Label>{{ t('translate.concurrency') }}</Label>
            <Input v-model="newTaskLimit" type="number" min="1" max="32" />
          </div>
        </div>

        <div
          class="rounded-lg border border-dashed p-4 text-center transition"
          :class="isDraggingDropzone ? 'border-primary bg-primary/5' : 'border-border'"
          @dragover.prevent="isDraggingDropzone = true"
          @dragleave.prevent="isDraggingDropzone = false"
          @drop.prevent="onDropFiles"
        >
          <input
            ref="fileInputRef"
            type="file"
            multiple
            accept=".txt,.srt,.vtt,.ass,.ssa,.md"
            class="hidden"
            @change="onFileInputChange"
          />
          <Button variant="secondary" size="sm" @click="triggerFilePick">
            <Upload class="size-4" />
            <span>{{ t('translate.pickFiles') }}</span>
          </Button>
          <p v-if="uploadFiles.length > 0" class="mt-2 flex items-center justify-center gap-1 text-xs text-success">
            <Check class="size-3.5" /> {{ t('translate.selectedFiles', { n: uploadFiles.length }) }}
          </p>
          <div v-if="creating && uploadProgress > 0" class="mt-3 space-y-1">
            <div class="flex justify-between text-[11px] text-muted-foreground">
              <span>{{ t('common.uploadingPct', { pct: uploadProgress }) }}</span>
            </div>
            <Progress :model-value="uploadProgress" />
          </div>

          <div v-if="desktopCapable" class="mt-3 flex justify-center gap-2 border-t border-border pt-3">
            <Button variant="outline" size="xs" @click="importFromDesktop(false)">
              <FileText class="size-3.5" />
              <span>{{ t('translate.desktopPickFile') }}</span>
            </Button>
            <Button variant="outline" size="xs" @click="importFromDesktop(true)">
              <FolderOpen class="size-3.5" />
              <span>{{ t('translate.desktopPickFolder') }}</span>
            </Button>
          </div>
        </div>
      </div>

      <div class="flex justify-end gap-2 pt-2">
        <Button variant="outline" size="sm" @click="showNewDialog = false">{{ t('common.cancel') }}</Button>
        <Button size="sm" :loading="creating" :disabled="uploadFiles.length === 0" @click="submitUploadProject">
          {{ t('translate.uploadAndCreate') }}
        </Button>
      </div>
    </Dialog>

    <ConfirmDialog
      :open="!!pendingDeleteProject"
      :title="t('common.confirmDeleteTitle')"
      :description="t('common.confirmDeleteProject', { name: pendingDeleteProject?.name ?? '' })"
      :loading="deletingProject"
      @update:open="!$event && (pendingDeleteProject = null)"
      @confirm="confirmRemoveProject"
    />
  </div>
</template>
