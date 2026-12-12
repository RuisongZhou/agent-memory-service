import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

export default defineConfig({
  base: './',
  build: { rolldownOptions: { input: 'manager.html' } },
  plugins: [react(), tailwindcss()],
})
