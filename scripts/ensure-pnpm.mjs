// 阻止用 npm / yarn 安装：仓库统一使用 pnpm（见 package.json 的 packageManager）。
const ua = process.env.npm_config_user_agent || "";
if (!ua.startsWith("pnpm/")) {
  console.error(
    "\n[softether-tray] 本项目使用 pnpm 管理依赖，请改用 pnpm 安装：\n\n" +
      "    pnpm install\n\n" +
      "（若尚未安装 pnpm：npm install -g pnpm 或 https://pnpm.io/installation）\n",
  );
  process.exit(1);
}
