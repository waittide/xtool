import { createI18n } from 'vue-i18n'

const messages = {
  'zh-CN': {
    app: {
      title: 'XTool',
      subtitle: 'AI 工具箱',
      desktop: '桌面客户端',
      web: 'Web 服务',
    },
    nav: {
      home: '工具箱首页',
      translate: '翻译工作台',
      subtitle: '字幕转写',
      settings: '模型与设置',
    },
    exportMode: {
      source_only: '仅原文',
      target_only: '仅译文',
      source_then_target: '先原文(一行)后译文(一行)',
      target_then_source: '先译文(一行)后原文(一行)',
    },
    common: {
      save: '保存',
      cancel: '取消',
      delete: '删除',
      export: '导出下载',
      loading: '加载中...',
      loginTitle: '访问验证',
      loginPlaceholder: '请输入访问密码',
      loginBtn: '登录',
    },
  },
  en: {
    app: {
      title: 'XTool',
      subtitle: 'AI Toolbox',
      desktop: 'Desktop',
      web: 'Web Server',
    },
    nav: {
      home: 'Toolbox Home',
      translate: 'Translate',
      subtitle: 'Subtitles & ASR',
      settings: 'Models & Settings',
    },
    exportMode: {
      source_only: 'Source Only',
      target_only: 'Translation Only',
      source_then_target: 'Source (line 1) + Translation (line 2)',
      target_then_source: 'Translation (line 1) + Source (line 2)',
    },
    common: {
      save: 'Save',
      cancel: 'Cancel',
      delete: 'Delete',
      export: 'Export',
      loading: 'Loading...',
      loginTitle: 'Authentication Required',
      loginPlaceholder: 'Enter access password',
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
