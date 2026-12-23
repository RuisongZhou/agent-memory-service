import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

export default defineConfig({
  base: './',
  build: {
    target: 'chrome101',
    rolldownOptions: { input: 'manager.html' },
  },
  plugins: [react(), tailwindcss()],
})
