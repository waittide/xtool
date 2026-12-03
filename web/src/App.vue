<script setup lang="ts">
import {
  Captions,
  Globe,
  Home,
  Languages,
  Lock,
  Monitor,
  Moon,
  Settings,
  Sun,
  Wrench,
} from 'lucide-vue-next'
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useSystemStore } from '@/stores/system'

const store = useSystemStore()
const route = useRoute()
const router = useRouter()
const { t } = useI18n()

const passwordInput = ref('')
const loginError = ref('')
const loggingIn = ref(false)

const navItems = computed(() => [
  { name: 'home', path: '/', label: t('nav.home'), icon: Home },
  { name: 'translate', path: '/translate', label: t('nav.translate'), icon: Languages },
  { name: 'subtitle', path: '/subtitle', label: t('nav.subtitle'), icon: Captions },
  { name: 'settings', path: '/settings', label: t('nav.settings'), icon: Settings },
])

onMounted(async () => {
  await store.init()
  // Restore last active tool from backend preferences when landing on root in desktop mode
  if (store.authenticated && route.path === '/' && store.preferences.last_tool) {
    const target = store.preferences.last_tool
    if (['translate', 'subtitle', 'settings'].includes(target)) {
      await router.replace(`/${target}`)
    }
  }
})

watch(
  () => route.name,
  (name) => {
    if (!store.ready || !store.authenticated || typeof name !== 'string') return
    if (name !== store.preferences.last_tool) {
      void store.savePreferences({ last_tool: name })
    }
  },
)

async function submitLogin() {
  loginError.value = ''
  loggingIn.value = true
  try {
    await store.login(passwordInput.value)
    passwordInput.value = ''
  } catch (err) {
    loginError.value = err instanceof Error ? err.message : '登录失败'
  } finally {
    loggingIn.value = false
  }
}

function cycleTheme() {
  const order: Array<'system' | 'light' | 'dark'> = ['system', 'light', 'dark']
  const idx = order.indexOf(store.preferences.theme)
  const next = order[(idx + 1) % order.length]
  void store.savePreferences({ theme: next })
}

function toggleLocale() {
  const next = store.preferences.locale === 'zh-CN' ? 'en' : 'zh-CN'
  void store.savePreferences({ locale: next })
}
</script>

<template>
  <div class="flex h-screen w-screen overflow-hidden bg-slate-50 text-slate-900 dark:bg-slate-950 dark:text-slate-100">
    <!-- Loading Screen -->
    <div v-if="!store.ready" class="flex flex-1 items-center justify-center">
      <div class="flex items-center gap-3 text-slate-500">
        <Wrench class="h-5 w-5 animate-spin text-indigo-500" />
        <span class="text-sm font-medium">{{ t('common.loading') }}</span>
      </div>
    </div>

    <!-- Web Password Gate -->
    <div v-else-if="!store.authenticated" class="flex flex-1 items-center justify-center p-6">
      <div class="w-full max-w-sm rounded-2xl border border-slate-200 bg-white p-6 shadow-xl dark:border-slate-800 dark:bg-slate-900">
        <div class="mb-5 flex items-center gap-3">
          <div class="flex h-10 w-10 items-center justify-center rounded-xl bg-indigo-600 text-white">
            <Lock class="h-5 w-5" />
          </div>
          <div>
            <h1 class="text-base font-semibold">{{ t('common.loginTitle') }}</h1>
            <p class="text-xs text-slate-500">XTool {{ store.info?.version }}</p>
          </div>
        </div>
        <form class="space-y-4" @submit.prevent="submitLogin">
          <input
            v-model="passwordInput"
            type="password"
            autofocus
            :placeholder="t('common.loginPlaceholder')"
            class="w-full rounded-lg border border-slate-300 bg-slate-50 px-3 py-2 text-sm outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-800"
          />
          <p v-if="loginError" class="text-xs text-rose-500">{{ loginError }}</p>
          <button
            type="submit"
            :disabled="loggingIn || !passwordInput"
            class="w-full rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
          >
            {{ t('common.loginBtn') }}
          </button>
        </form>
      </div>
    </div>

    <!-- Main Toolbox Shell -->
    <template v-else>
      <aside class="flex w-56 shrink-0 flex-col border-r border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <div class="flex items-center gap-2.5 border-b border-slate-200 px-4 py-3.5 dark:border-slate-800">
          <div class="flex h-8 w-8 items-center justify-center rounded-lg bg-indigo-600 text-white shadow-sm">
            <Wrench class="h-4 w-4" />
          </div>
          <div class="min-w-0">
            <div class="flex items-center gap-1.5">
              <span class="font-semibold tracking-tight">{{ t('app.title') }}</span>
              <span class="rounded bg-indigo-50 px-1.5 py-0.5 text-[10px] font-medium text-indigo-600 dark:bg-indigo-950 dark:text-indigo-300">
                {{ store.isDesktop ? t('app.desktop') : t('app.web') }}
              </span>
            </div>
            <p class="truncate text-[11px] text-slate-500">{{ t('app.subtitle') }}</p>
          </div>
        </div>

        <nav class="flex-1 space-y-1 p-2.5">
          <RouterLink
            v-for="item in navItems"
            :key="item.name"
            :to="item.path"
            class="flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium transition-colors"
            :class="
              route.name === item.name
                ? 'bg-indigo-50 text-indigo-700 dark:bg-indigo-950/70 dark:text-indigo-300'
                : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-slate-100'
            "
          >
            <component :is="item.icon" class="h-4 w-4 shrink-0" />
            <span class="truncate">{{ item.label }}</span>
          </RouterLink>
        </nav>

        <div class="border-t border-slate-200 p-3 dark:border-slate-800">
          <div class="flex items-center justify-between gap-1">
            <button
              type="button"
              class="flex flex-1 items-center justify-center gap-1.5 rounded-lg border border-slate-200 px-2 py-1.5 text-xs text-slate-600 hover:bg-slate-100 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
              @click="cycleTheme"
            >
              <Sun v-if="store.preferences.theme === 'light'" class="h-3.5 w-3.5" />
              <Moon v-else-if="store.preferences.theme === 'dark'" class="h-3.5 w-3.5" />
              <Monitor v-else class="h-3.5 w-3.5" />
              <span>{{ store.preferences.theme }}</span>
            </button>
            <button
              type="button"
              class="flex items-center justify-center gap-1 rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs text-slate-600 hover:bg-slate-100 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
              @click="toggleLocale"
            >
              <Globe class="h-3.5 w-3.5" />
              <span>{{ store.preferences.locale === 'zh-CN' ? '中' : 'EN' }}</span>
            </button>
          </div>
          <p class="mt-2 truncate text-center text-[10px] text-slate-400">
            build {{ store.info?.build_id }}
          </p>
        </div>
      </aside>

      <main class="relative flex min-w-0 flex-1 flex-col overflow-hidden">
        <RouterView />
      </main>
    </template>

    <!-- Toast Notification -->
    <div
      v-if="store.toastMessage"
      class="fixed right-5 bottom-5 z-50 rounded-xl px-4 py-2.5 text-sm font-medium text-white shadow-lg transition-all"
      :class="{
        'bg-slate-900 dark:bg-slate-700': store.toastMessage.tone === 'info',
        'bg-emerald-600': store.toastMessage.tone === 'success',
        'bg-rose-600': store.toastMessage.tone === 'error',
      }"
    >
      {{ store.toastMessage.text }}
    </div>
  </div>
</template>
