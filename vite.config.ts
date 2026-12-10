import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

// Tauri 开发服务器固定用 1420 端口，和 src-tauri/tauri.conf.json 里的
// devUrl 保持一致；strictPort 为 true，端口被占时直接报错，不静默换端口。
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});
