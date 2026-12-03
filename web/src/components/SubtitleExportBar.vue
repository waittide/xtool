<script setup lang="ts">
import { Download } from 'lucide-vue-next'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useSystemStore } from '@/stores/system'
import type { SubtitleExportMode, SubtitleFormat } from '@/types/api'

const props = defineProps<{
  buildUrl: (format: SubtitleFormat, mode: SubtitleExportMode) => string
  isTextOnly?: boolean
  disabled?: boolean
}>()

const store = useSystemStore()
const { t } = useI18n()

const formats: Array<{ value: SubtitleFormat; label: string }> = [
  { value: 'srt', label: 'SRT (.srt)' },
  { value: 'vtt', label: 'WebVTT (.vtt)' },
  { value: 'ass', label: 'ASS (.ass)' },
  { value: 'txt', label: 'TXT (.txt)' },
]

const modes = computed<Array<{ value: SubtitleExportMode; label: string }>>(() => [
  { value: 'source_only', label: t('exportMode.source_only') },
  { value: 'target_only', label: t('exportMode.target_only') },
  { value: 'source_then_target', label: t('exportMode.source_then_target') },
  { value: 'target_then_source', label: t('exportMode.target_then_source') },
])

function onFormatChange(e: Event) {
  const val = (e.target as HTMLSelectElement).value as SubtitleFormat
  void store.savePreferences({ subtitle_export_format: val })
}

function onModeChange(e: Event) {
  const val = (e.target as HTMLSelectElement).value as SubtitleExportMode
  void store.savePreferences({ subtitle_export_mode: val })
}

function triggerExport() {
  const fmt: SubtitleFormat = props.isTextOnly ? 'txt' : store.preferences.subtitle_export_format
  const mode: SubtitleExportMode = store.preferences.subtitle_export_mode
  const url = props.buildUrl(fmt, mode)
  const a = document.createElement('a')
  a.href = url
  a.download = ''
  document.body.appendChild(a)
  a.click()
  a.remove()
}
</script>

<template>
  <div class="flex flex-wrap items-center gap-2">
    <select
      v-if="!isTextOnly"
      :value="store.preferences.subtitle_export_format"
      class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
      @change="onFormatChange"
    >
      <option v-for="f in formats" :key="f.value" :value="f.value">{{ f.label }}</option>
    </select>

    <select
      :value="store.preferences.subtitle_export_mode"
      class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
      @change="onModeChange"
    >
      <option v-for="m in modes" :key="m.value" :value="m.value">{{ m.label }}</option>
    </select>

    <button
      type="button"
      :disabled="disabled"
      class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-emerald-500 disabled:opacity-50"
      @click="triggerExport"
    >
      <Download class="h-3.5 w-3.5" />
      <span>{{ t('common.export') }}</span>
    </button>
  </div>
</template>
