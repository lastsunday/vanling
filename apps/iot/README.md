# apps/iot

Vanling 的 ESP32 固件：S3 是产品靶，C6 是冒烟靶。

```sh
moon run iot:check-s3   # 改完先查（只 type-check，不链接）
moon run iot:flash-s3   # 编 + 烧产品靶；两块板都插着时带 IOT_PORT=/dev/cu.usbmodem…
moon run iot:tool -- log s3 --until panic  # 复位抓串口，见关键词/静默/超时即收；--grep 只留匹配行；查 ELF 用 elf stack / symbol / addr / disasm
moon run devtool:tool -- wait http http://127.0.0.1:3000/  # 其余通用命令（wait/run/tail/replace/docs）见 apps/devtool
```

命令、端口与复位、编译期变量、症状速查：[开发文档 / 速查](../../docs/content/roadmap/cheatsheet.md)。
分层与组合见 [architecture](../../docs/content/development/iot/architecture.md)，安装与产物见 [flashing](../../docs/content/development/iot/flashing.md)。
