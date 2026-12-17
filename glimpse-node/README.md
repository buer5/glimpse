# Glimpse Node (24/7 常开节点)

轻量级无界面常开节点，运行在你的 Linux 服务器 / NAS / 树莓派上。当 Windows 电脑关机或睡眠时，继续执行派发的 Bot 任务、例行任务与网页盯梢，并安全接收本机自动同步的数据库备份。

**安全边界**：节点强制只允许绑定与访问 **局域网私网地址（RFC1918）**、**Tailscale（`100.64.0.0/10` / `fd7a:...`）** 或 **本机回环（`127.0.0.1`）**，拒绝绑定 `0.0.0.0` 或公网地址，且所有接口需要 Bearer Token 鉴权。

## 编译与运行（Linux）

```bash
cd glimpse-node
cargo build --release
# 绑定到你的 Tailscale IP 或局域网 IP（例如 100.64.0.12:7427 或 192.168.1.50:7427）
GLIMPSE_NODE_BIND=100.64.0.12:7427 ./target/release/glimpse-node
```

首次启动会在 `~/.glimpse-node/node.json` 自动生成随机 `token` 并在控制台打印；将地址与 Token 填入 Windows 大窗口的 **「节点」** 页即可连接。

## systemd 常驻部署

```bash
sudo cp target/release/glimpse-node /usr/local/bin/glimpse-node
sudo cp glimpse-node.service /etc/systemd/system/glimpse-node.service
# 编辑 /etc/systemd/system/glimpse-node.service 中的 GLIMPSE_NODE_BIND 为你的 Tailscale / LAN IP
sudo systemctl daemon-reload
sudo systemctl enable --now glimpse-node
```
