<script setup lang="ts">
import { LogOut, Monitor, Moon, Sun } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  Badge,
  Button,
  Card,
  Label,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Tabs,
  TabsList,
  TabsTrigger,
} from '@/components/ui'
import { useSystemStore } from '@/stores/system'
import type { SubtitleExportMode, SubtitleFormat, UiPreferences } from '@/types/api'

const store = useSystemStore()
const { t } = useI18n()
const activeTab = ref<'general' | 'appearance' | 'system'>('general')

const llmNames = computed(() => Object.keys(store.llmProviders))
const visionLlmNames = computed(() =>
  store.visionLlmNames.length > 0 ? store.visionLlmNames : llmNames.value,
)
const asrNames = computed(() => Object.keys(store.asrProviders))
const localAsrModels = computed(() => store.models.filter((m) => m.category === 'asr'))
const localOcrModels = computed(() =>
  store.models.filter((m) => m.category === 'ocr' && m.role === 'rec'),
)

const themes = computed<Array<{ value: UiPreferences['theme']; label: string; icon: typeof Sun }>>(
  () => [
    { value: 'system', label: t('settings.themeSystem'), icon: Monitor },
    { value: 'light', label: t('settings.themeLight'), icon: Sun },
    { value: 'dark', label: t('settings.themeDark'), icon: Moon },
  ],
)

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
</script>

<template>
  <div class="flex flex-1 flex-col overflow-hidden">
    <header class="flex items-center justify-between border-b border-border bg-card px-6 py-3.5">
      <h1 class="text-base font-semibold tracking-tight">{{ t('nav.settings') }}</h1>
      <Tabs
        :model-value="activeTab"
        @update:model-value="activeTab = $event as 'general' | 'appearance' | 'system'"
      >
        <TabsList>
          <TabsTrigger value="general">{{ t('settings.general') }}</TabsTrigger>
          <TabsTrigger value="appearance">{{ t('settings.appearance') }}</TabsTrigger>
          <TabsTrigger value="system">{{ t('settings.systemTab') }}</TabsTrigger>
        </TabsList>
      </Tabs>
    </header>

    <div class="flex-1 overflow-y-auto p-6">
      <div class="mx-auto max-w-2xl">
        <!-- General -->
        <Card v-if="activeTab === 'general'" class="divide-y divide-border">
          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.uiLanguage') }}</Label>
            <Select
              :model-value="store.preferences.locale"
              @update:model-value="store.savePreferences({ locale: $event as UiPreferences['locale'] })"
            >
              <SelectTrigger size="sm" class="w-44">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="zh-CN">简体中文</SelectItem>
                <SelectItem value="en">English</SelectItem>
              </SelectContent>
            </Select>
          </div>

          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.defaultLlm') }}</Label>
            <Select
              :model-value="store.preferences.default_llm_provider || undefined"
              @update:model-value="store.savePreferences({ default_llm_provider: $event })"
            >
              <SelectTrigger size="sm" class="w-44">
                <SelectValue :placeholder="t('common.unset')" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="name in llmNames" :key="name" :value="name">{{ name }}</SelectItem>
              </SelectContent>
            </Select>
          </div>

          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.defaultRemoteAsr') }}</Label>
            <Select
              :model-value="store.preferences.default_asr_provider || undefined"
              @update:model-value="store.savePreferences({ default_asr_provider: $event })"
            >
              <SelectTrigger size="sm" class="w-44">
                <SelectValue :placeholder="t('common.unset')" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="name in asrNames" :key="name" :value="name">{{ name }}</SelectItem>
              </SelectContent>
            </Select>
          </div>

          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.defaultLocalAsr') }}</Label>
            <Select
              :model-value="store.preferences.default_local_asr_model"
              @update:model-value="store.savePreferences({ default_local_asr_model: $event })"
            >
              <SelectTrigger size="sm" class="w-44">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="m in localAsrModels" :key="m.id" :value="m.id">
                  {{ m.id }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>

          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.defaultLocalOcr') }}</Label>
            <Select
              :model-value="store.preferences.default_local_ocr_model"
              @update:model-value="store.savePreferences({ default_local_ocr_model: $event })"
            >
              <SelectTrigger size="sm" class="w-44">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="m in localOcrModels" :key="m.id" :value="m.id">
                  {{ m.id }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>

          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.defaultRemoteOcr') }}</Label>
            <Select
              :model-value="store.preferences.default_remote_ocr_provider || undefined"
              @update:model-value="store.savePreferences({ default_remote_ocr_provider: $event })"
            >
              <SelectTrigger size="sm" class="w-44">
                <SelectValue :placeholder="t('common.unset')" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="name in visionLlmNames" :key="name" :value="name">
                  {{ name }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>

          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.defaultSubtitleFormat') }}</Label>
            <Select
              :model-value="store.preferences.subtitle_export_format"
              @update:model-value="store.savePreferences({ subtitle_export_format: $event as SubtitleFormat })"
            >
              <SelectTrigger size="sm" class="w-44">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="f in formats" :key="f.value" :value="f.value">
                  {{ f.label }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>

          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.defaultExportMode') }}</Label>
            <Select
              :model-value="store.preferences.subtitle_export_mode"
              @update:model-value="store.savePreferences({ subtitle_export_mode: $event as SubtitleExportMode })"
            >
              <SelectTrigger size="sm" class="w-44">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem v-for="m in modes" :key="m.value" :value="m.value">
                  {{ m.label }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
        </Card>

        <!-- Appearance -->
        <Card v-else-if="activeTab === 'appearance'" class="p-5">
          <Label class="mb-3 block">{{ t('settings.theme') }}</Label>
          <div class="grid grid-cols-3 gap-3">
            <Card
              v-for="item in themes"
              :key="item.value"
              class="flex cursor-pointer flex-col items-center gap-2 p-4 transition"
              :class="
                store.preferences.theme === item.value
                  ? 'border-foreground bg-accent'
                  : 'hover:border-foreground/30'
              "
              @click="store.savePreferences({ theme: item.value })"
            >
              <component :is="item.icon" class="size-5" />
              <span class="text-xs font-medium">{{ item.label }}</span>
            </Card>
          </div>
        </Card>

        <!-- System Diagnostics & Account -->
        <Card v-else class="divide-y divide-border text-xs">
          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.version') }}</Label>
            <span class="font-mono text-muted-foreground">
              v{{ store.info?.version }} ({{ store.info?.build_id }})
            </span>
          </div>

          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.runtimeMode') }}</Label>
            <Badge variant="secondary">
              {{ store.isDesktop ? t('app.desktop') : t('app.web') }}
            </Badge>
          </div>

          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.ffmpegStatus') }}</Label>
            <div class="flex min-w-0 items-center gap-2">
              <Badge :variant="store.info?.ffmpeg_available ? 'success' : 'destructive'">
                {{ store.info?.ffmpeg_available ? t('common.available') : t('common.unavailable') }}
              </Badge>
              <span
                v-if="store.info?.ffmpeg_version"
                class="max-w-72 truncate font-mono text-[11px] text-muted-foreground"
                :title="store.info.ffmpeg_version"
              >
                {{ store.info.ffmpeg_version }}
              </span>
            </div>
          </div>

          <div class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.localEngines') }}</Label>
            <div class="flex flex-wrap items-center gap-1.5">
              <Badge :variant="store.info?.capabilities.local_onnx ? 'secondary' : 'outline'">
                ONNX ASR
              </Badge>
              <Badge :variant="store.info?.capabilities.local_ocr ? 'secondary' : 'outline'">
                Local OCR
              </Badge>
              <Badge :variant="store.info?.capabilities.diarize ? 'secondary' : 'outline'">
                Diarize
              </Badge>
            </div>
          </div>

          <div v-if="store.info?.data_dir" class="flex items-center justify-between gap-4 p-4">
            <Label>{{ t('settings.dataDir') }}</Label>
            <span class="max-w-96 truncate font-mono text-[11px] text-muted-foreground" :title="store.info.data_dir">
              {{ store.info.data_dir }}
            </span>
          </div>

          <div
            v-if="store.info?.auth_required && !store.isDesktop"
            class="flex items-center justify-between gap-4 p-4"
          >
            <Label>{{ t('settings.account') }}</Label>
            <Button variant="outline" size="xs" class="text-destructive" @click="store.logout()">
              <LogOut class="size-3.5" />
              <span>{{ t('app.logout') }}</span>
            </Button>
          </div>
        </Card>
      </div>
    </div>
  </div>
</template>
