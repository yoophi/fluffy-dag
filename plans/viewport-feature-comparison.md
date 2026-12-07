# PromptDAG와 fluffy-mind의 캔버스 화면 조작 비교

2026-12-07 로컬 소스 기준으로 PromptDAG `423fb06`과 fluffy-mind `8003c96`을 비교했다. 범위는 문서 안에서 보이는 위치와 배율을 바꾸는 기능, 관련 입력 방식 및 MCP 제어다. fluffy-mind의 마인드맵과 노드 그래프는 같은 뷰포트 훅을 사용하되, 각 보기의 배율과 위치를 따로 관리한다. [보기 구성][canvas] · [뷰포트 구현][viewport]

| 조작 | PromptDAG | fluffy-mind |
|---|---|---|
| 드래그로 화면 이동 | 화면 위에서 Space를 누르고 끌면 노드·연결점 위에서도 팬한다. 가운데 버튼 드래그와 스크롤로도 이동한다. 빈 곳의 일반 드래그는 영역 선택이다. | **일부 지원.** 두 보기 모두 빈 곳을 왼쪽 버튼으로 끌거나 일반 휠·트랙패드 스크롤로 이동한다. 노드 위 Space+드래그와 가운데 버튼 팬은 미지원이다. 마인드맵에서 노드 드래그는 가지 이동, 노드 그래프에서는 시뮬레이션 노드 이동이다. [DAG 팬][pd-css] · [DAG 입력 설정][pd-editor] · [Fluffy 드래그][drag] · [휠 처리][viewport] |
| 확대·축소와 전체 맞춤 | 확대·축소 및 전체 맞춤 버튼. 캔버스 배율 범위 0.01–32배. | **기본 조작 지원.** 양쪽 보기에 ± 버튼, 현재 배율 표시, Fit map 버튼이 있다. 버튼은 화면 중심에서, Ctrl/⌘+휠은 포인터 위치에서 줌한다. 수동 확대 상한은 2배이며 전체 맞춤은 최대 1배다. [DAG 배율][pd-editor] · [Fluffy 도구 버튼][buttons] · [배율 계산][viewport] |
| 드래그한 사각형을 확대·중앙 정렬 | 영역 확대 버튼을 누르고 임의 방향으로 드래그한다. Esc로 취소한다. | **미지원.** 일부 영역을 크게 보려면 확대와 위치 이동을 조합한다. [영역 확대 구현][region] · [Fluffy 도구 버튼][buttons] |
| 조작 단축키와 잠금 | `+` 또는 `=` 확대, `-` 축소, `F` 전체 맞춤, `L` 캔버스 오브젝트 조작 잠금·해제. 마지막 기능은 줌 고정과 다르다. | **전용 단축키와 사용자 조작 잠금 미지원.** 확대·축소·맞춤은 버튼으로 실행한다. 선택한 토픽에서 글자를 입력하면 제목 편집이 시작되므로 같은 키를 배정할 때 편집 포커스를 고려해야 한다. [DAG 키 처리][pd-keys] · [Fluffy 단축키][keys] · [토픽 입력][canvas] |
| 창 크기 변경 시 맞춤 | ‘화면 맞춤 유지’를 켜면 창 크기에 따라 다시 맞춘다. 수동 이동·확대는 자유 탐색으로 돌아간다. | **일부 지원.** 기본 맞춤 상태에서는 레이아웃과 화면 크기로 뷰를 계산한다. 캔버스 폭이 달라지면 수동 뷰를 초기화한다. 높이만 달라질 때는 수동 뷰를 강제로 초기화하지 않는다. 맞춤 유지·자유 탐색을 직접 전환하는 버튼은 없다. [DAG 맞춤 모드][pd-fit] · [Fluffy 리사이즈 처리][viewport] |
| MCP 업데이트와 화면 제어 | 기존 문서가 MCP로 갱신되면 전체 맞춤 모드가 켜진다. 에이전트가 `fit_view`로 한 번 맞추거나 `set_zoom_mode`로 모드를 지정할 수도 있다. | **기존 수동 뷰를 맞춤으로 전환하는 정책과 전용 MCP 도구 미지원.** 새 맵은 기본적으로 맞춰지고, 이미 기본 맞춤인 창에서는 변경이 반영될 수 있다. 기존 맵을 수정하는 MCP 핸들러는 맵과 선택 상태를 갱신한다. [DAG 갱신][pd-fit] · [DAG MCP][pd-mcp] · [Fluffy 갱신][fm-sync] · [Fluffy MCP][fm-mcp] |

PromptDAG의 최근 변경은 [창 크기 변경 시 맞춤 유지](https://github.com/yoophi/prompt-dag/commit/c3dcea7), [노드 위 Space 팬](https://github.com/yoophi/prompt-dag/commit/779d20c), [캔버스 단축키](https://github.com/yoophi/prompt-dag/commit/f6ecea3), [영역 확대](https://github.com/yoophi/prompt-dag/commit/28fbd1d), [MCP 변경 시 재맞춤](https://github.com/yoophi/prompt-dag/commit/c840044)에서 확인했다. 기본 줌·팬과 최근 추가된 입력 방식의 차이를 구분했다.

[canvas]: https://github.com/yoophi/fluffy-mind/blob/8003c96/apps/fluffy-mind/src/entities/mind-map/ui/mind-map-canvas.tsx
[viewport]: https://github.com/yoophi/fluffy-mind/blob/8003c96/apps/fluffy-mind/src/entities/mind-map/ui/use-viewport.ts#L8-L109
[drag]: https://github.com/yoophi/fluffy-mind/blob/8003c96/apps/fluffy-mind/src/entities/mind-map/ui/mind-map-canvas.tsx#L158-L218
[buttons]: https://github.com/yoophi/fluffy-mind/blob/8003c96/apps/fluffy-mind/src/entities/mind-map/ui/mind-map-canvas.tsx#L360-L365
[keys]: https://github.com/yoophi/fluffy-mind/blob/8003c96/docs/keyboard-shortcuts.md
[fm-sync]: https://github.com/yoophi/fluffy-mind/blob/8003c96/apps/fluffy-mind/src/features/edit-map/model/use-editor.ts#L113-L135
[fm-mcp]: https://github.com/yoophi/fluffy-mind/blob/8003c96/apps/fluffy-mind/src-tauri/src/inbound/mcp.rs
[pd-editor]: https://github.com/yoophi/prompt-dag/blob/423fb06/apps/prompt-dag/src/pages/editor/ui/editor-page.tsx#L300-L333
[pd-css]: https://github.com/yoophi/prompt-dag/blob/423fb06/apps/prompt-dag/src/pages/editor/ui/editor-page.css#L64-L67
[pd-keys]: https://github.com/yoophi/prompt-dag/blob/423fb06/apps/prompt-dag/src/pages/editor/ui/editor-page.tsx#L135-L152
[pd-fit]: https://github.com/yoophi/prompt-dag/blob/423fb06/apps/prompt-dag/src/pages/editor/ui/editor-page.tsx#L75-L111
[region]: https://github.com/yoophi/prompt-dag/blob/423fb06/apps/prompt-dag/src/pages/editor/ui/canvas-controls.tsx
[pd-mcp]: https://github.com/yoophi/prompt-dag/blob/423fb06/apps/prompt-dag/src-tauri/src/inbound/mcp_http.rs#L209-L279
