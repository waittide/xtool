<script setup lang="ts">
import { Download } from 'lucide-vue-next'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { Button, Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui'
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

function onFormatChange(val: string) {
  void store.savePreferences({ subtitle_export_format: val as SubtitleFormat })
}

function onModeChange(val: string) {
  void store.savePreferences({ subtitle_export_mode: val as SubtitleExportMode })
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
    <Select
      v-if="!isTextOnly"
      :model-value="store.preferences.subtitle_export_format"
      @update:model-value="onFormatChange"
    >
      <SelectTrigger size="sm" class="w-32">
        <SelectValue :placeholder="t('common.format')" />
      </SelectTrigger>
      <SelectContent>
        <SelectItem v-for="f in formats" :key="f.value" :value="f.value">
          {{ f.label }}
        </SelectItem>
      </SelectContent>
    </Select>

    <Select
      :model-value="store.preferences.subtitle_export_mode"
      @update:model-value="onModeChange"
    >
      <SelectTrigger size="sm" class="w-52">
        <SelectValue :placeholder="t('common.exportContent')" />
      </SelectTrigger>
      <SelectContent>
        <SelectItem v-for="m in modes" :key="m.value" :value="m.value">
          {{ m.label }}
        </SelectItem>
      </SelectContent>
    </Select>

    <Button size="sm" variant="default" :disabled="disabled" @click="triggerExport">
      <Download class="size-3.5" />
      <span>{{ t('common.export') }}</span>
    </Button>
  </div>
</template>
