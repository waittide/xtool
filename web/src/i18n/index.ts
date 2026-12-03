import { createI18n } from 'vue-i18n'

const messages = {
  'zh-CN': {
    app: {
      title: 'XTool',
      desktop: '桌面端',
      web: 'Web',
    },
    nav: {
      home: '首页',
      translate: '翻译',
      subtitle: '字幕',
      models: '模型',
      settings: '设置',
    },
    settings: {
      general: '通用',
      appearance: '外观',
    },
    exportMode: {
      source_only: '仅原文',
      target_only: '仅译文',
      source_then_target: '先原文后译文',
      target_then_source: '先译文后原文',
    },
    common: {
      save: '保存',
      cancel: '取消',
      delete: '删除',
      export: '导出',
      loading: '加载中...',
      loginTitle: '访问验证',
      loginPlaceholder: '请输入密码',
      loginBtn: '登录',
    },
  },
  en: {
    app: {
      title: 'XTool',
      desktop: 'Desktop',
      web: 'Web',
    },
    nav: {
      home: 'Home',
      translate: 'Translate',
      subtitle: 'Subtitles',
      models: 'Models',
      settings: 'Settings',
    },
    settings: {
      general: 'General',
      appearance: 'Appearance',
    },
    exportMode: {
      source_only: 'Source Only',
      target_only: 'Target Only',
      source_then_target: 'Source + Target',
      target_then_source: 'Target + Source',
    },
    common: {
      save: 'Save',
      cancel: 'Cancel',
      delete: 'Delete',
      export: 'Export',
      loading: 'Loading...',
      loginTitle: 'Sign In',
      loginPlaceholder: 'Enter password',
      loginBtn: 'Sign In',
    },
  },
}

export const i18n = createI18n({
  legacy: false,
  locale: 'zh-CN',
  fallbackLocale: 'en',
  messages,
})
