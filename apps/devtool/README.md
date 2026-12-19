# devtool

宿主通用命令：等条件、有界执行、跟文件、断言替换、变更检查映射、规则扫描、文档哈希。入口
`moon run devtool:tool -- <命令>`。

```sh
moon run devtool:tool -- wait tcp 127.0.0.1:3000 --timeout 120s
moon run devtool:tool -- run --timeout 300s --grep error --context 2 --max-lines 80 -- cargo test
moon run devtool:tool -- tail /tmp/build.log --until "Finished"
moon run devtool:tool -- replace --glob 'apps/iot-ui/tests/**/*.tsx' --old @old.txt --new @new.txt --expect 3
moon run devtool:tool -- affected --run
moon run devtool:tool -- scan --changed
moon run devtool:tool -- docs translation --write
```

退出码：`0` 满足、`1` 跑完但条件为假、`2` 用法、`3` 前置失败、`124` 超时。
命令表与注意事项见 [速查](../../docs/content/roadmap/cheatsheet.md#devtool)。
