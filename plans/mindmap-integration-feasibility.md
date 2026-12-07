# fluffy-mind의 마인드맵을 PromptDAG에 통합할 때의 장단점

**같은 아이디어를 구체화한 뒤 실행 계획으로 옮기는 일이 잦다면, PromptDAG에서 마인드맵을 별도 문서 종류로 여는 방식을 권한다.** 마인드맵에서는 기존 가지·아웃라인·노트를 편집하고, 실행하기로 정한 항목만 선택해 DAG 초안으로 복사한다. 두 앱을 오가는 일이 드물거나 선택 항목만 넘기면 충분하다면, 두 앱을 유지하면서 복사 기능부터 만드는 편이 경제적이다.

조사는 2026년 12월 7일의 로컬 소스와 예제 문서 기준이다. fluffy-mind는 `8003c96`, PromptDAG는 `423fb06`이다. 아래의 구현 난이도는 변경해야 할 코드와 데이터 계약에 따른 상대 평가이며, 개발 기간·실행 속도·번들 크기는 측정하지 않았다. [fluffy-mind 소스][fm] · [PromptDAG 소스][pd]

## 사용자에게 생기는 이점과 모델의 차이

fluffy-mind의 실제 예제에는 12개 토픽이 있다. 루트 아래 **편집 화면·다중 창·저장과 변경 보호**가 같은 수준의 주제다. ‘첫 저장 시 위치 선택’을 다른 가지로 옮기는 것은 분류 변경이다. 반면 PromptDAG 기본 예제에서는 **구현과 테스트 작성** 두 작업이 모두 끝나야 **검증**으로 진행한다. 검증에는 선행 작업이 둘이지만 마인드맵의 각 하위 토픽은 부모 하나만 갖는다. 마인드맵에서 가까운 항목을 자동으로 선행·후행 작업으로 잇거나, DAG를 트리로 저장하면서 두 번째 선행 관계를 버리면 원래 의도가 달라진다. [마인드맵 예제][fm-example] · [DAG 예제][pd-example] · [트리 검증][fm-domain] · [프롬프트 합성][pd-model]

| 비교 항목 | 통합의 장점 | 비용과 실패하기 쉬운 지점 |
|---|---|---|
| 아이디어에서 실행까지 | Markdown 개요를 읽고 아이디어를 좌우 가지로 나눈 뒤, 채택한 가지에서 작업 제목과 설명을 가져올 수 있다. 사용자는 제목과 노트를 다시 입력할 필요가 없다. | 토픽에는 대안·질문·자료도 섞인다. 작업으로 만들 항목과 실행 순서는 사용자가 정해야 한다. 토픽 노트 전체를 실행 지시로 사용하는 것은 별도의 선택이어야 한다. [Markdown 가져오기][fm-md] · [노드·실행 프롬프트][pd-model] |
| 편집 경험 | 자식·형제 추가, 가지 전체 이동, 아웃라인 들여쓰기, Markdown 노트까지 이미 구현되어 있다. 좌우 트리 배치와 한글 조합 입력 처리도 재사용할 수 있다. | 마인드맵 화살표는 친족 토픽을 선택하고 DAG 화살표는 선택한 노드를 움직인다. 마인드맵 빈 배경 드래그는 이동, DAG 빈 배경 드래그는 영역 선택이다. 한 캔버스에 동시 적용하면 키 한 번이나 드롭 한 번의 의미가 모호해진다. [트리 편집 함수][fm-edit] · [단축키][fm-keys] · [DAG 편집기][pd-editor] |
| 구현 재사용 | 양쪽이 React 19·Tauri 2와 공유 UI를 사용한다. 두 저장소의 `vendor/agentic-workspace`는 동일한 커밋 `c3aafbe`를 가리킨다. 창 외관과 UI 구성요소를 맞추는 비용이 낮다. | 내부 캔버스는 다르다. PromptDAG는 React Flow, fluffy-mind는 자체 캔버스·포인터 처리·노드 실측을 사용한다. `node_graph`는 같은 트리를 D3 force로 배치하는 보기다. 이를 DAG 실행 편집기로 바꾸려면 별도의 관계 편집이 필요하다. [두 앱의 패키지][fm-package] · [PromptDAG 패키지][pd-package] · [마인드맵 캔버스][fm-canvas] · [공유 UI 커밋][shared] |
| 파일과 저장 | 기존 `.mindmap.yaml`을 그대로 열면 사용자가 보유한 문서·좌우 가지·노트와 원본 Markdown 내보내기를 이어 쓸 수 있다. | 마인드맵 디스크 YAML은 `format: fluffy-mind`, `schemaVersion: 2`에 맵·레이아웃·선택적 원문을 담는다. MCP와 레거시 JSON의 맵은 v1이다. DAG의 `version: 2`와 구조가 다르다. 기존 YAML의 노트 편집은 포커스를 잃으면 파일에도 반영된다. 파일 판별, 저장 완료 시점, 미저장 경고를 문서 종류별로 검증해야 한다. [파일 형식][fm-yaml] · [실제 코덱과 왕복 테스트][fm-store] · [노트 저장][fm-hook] · [DAG 저장 모델][pd-store] |
| MCP와 유지보수 | 한 앱에서 에이전트가 마인드맵을 읽고 선택한 가지로 DAG를 만든 뒤 계획을 갱신할 수 있다. 다이어그램 종류가 늘어날 때도 문서 종류별 도구를 배정하는 구조를 활용할 수 있다. | fluffy-mind는 창 ID와 문자열 revision, PromptDAG는 문서 UUID·창 ID와 숫자 expectedVersion을 사용한다. 이름이 같은 안내 도구, 창 라우팅, 충돌 처리, 기존 플러그인 호환을 설계해야 한다. Fluffy의 rmcp·Markdown 파서와 DAG의 자체 MCP 처리기·YAML 코덱까지 모두 복제하면 두 구현의 수정 사항을 추적해야 한다. [마인드맵 도구][fm-mcp] · [Fluffy Rust 의존성][fm-cargo] · [DAG 도구][pd-mcp] · [DAG Rust 의존성][pd-cargo] |

## 통합 선택지

| 방식 | 적합한 목표 | 상대 비용과 포기하는 것 |
|---|---|---|
| **두 앱 유지 + 선택 가지 가져오기** | 필요한 몇 개의 토픽을 작업으로 승격 | 가장 낮다. 입력은 기존 파일이나 열린 창의 맵을 읽고, 출력은 새 DAG 초안으로 한정한다. 마인드맵을 고치려면 fluffy-mind로 돌아간다. Markdown 목록으로만 넘기면 좌우 배치, ID, 화면 위치까지 보존하는 교환은 어렵다. |
| **한 앱 + 문서별 편집기** | 한 앱에서 아이디어 정리와 실행 계획 작성을 반복 | 중간이다. 창·열기·저장 메뉴와 MCP 진입점을 공유하고 트리 편집기와 DAG 편집기는 각 문서에서만 활성화한다. 공통 UI가 있어도 두 편집기에 대한 키보드·저장·회귀 검증은 남는다. |
| **한 캔버스에 토픽과 작업을 섞음** | 같은 화면에서 아이디어와 구현 작업의 대응을 계속 추적 | 가장 높다. 포함 관계와 실행 의존성 각각의 선 타입, 검증, 자동 배치, 수동 이동, 삭제 전파, 필터링과 프롬프트 합성 규칙이 필요하다. 같은 화면이 필수라면 먼저 원본 가지를 옆에서 보고 DAG 작업과 연결하는 방식을 시험할 수 있다. |

## 권장하는 첫 범위

1. **선택 가지를 DAG 초안으로 복사한다.** 원본 맵은 보존하고, 선택한 토픽 제목으로 독립 작업을 만든다. 원하면 노트를 설명에 복사하고 상위 주제를 DAG 배경 그룹 이름으로 사용한다. 부모·자식과 형제 순서는 배치에 활용하며 실행 선은 사용자가 지정한다. 기존 맵에서 같은 가지를 재전송할 때 새 복사본 생성인지 기존 초안 갱신인지 표시한다. 자동 갱신이 필요해질 때 문서와 토픽의 안정적인 식별자를 설계한다.
2. **왕복 작업이 잦으면 별도 마인드맵 문서 모드를 추가한다.** fluffy-mind의 트리 모델·검증, 순수 편집 함수, 정적 레이아웃, 기존 YAML 코덱을 재사용하고 창 명령 어댑터를 붙인다. 키 이벤트와 미저장 처리는 활성 문서가 소유한다. 두 제품을 계속 배포한다면 공통 코어 패키지의 한 곳에서 버그를 고친다. D3 보기와 CodeMirror·GFM 노트 UI는 필요 기능에 맞춰 점진적으로 탑재할 수 있다. 저장 코덱은 해당 UI가 아직 없어도 기존 필드를 왕복 보존해야 한다. [편집 함수][fm-edit] · [배치][fm-layout] · [프런트엔드 의존성][fm-package]
3. **도입 여부를 왕복 테스트로 판단한다.** ① 기존 맵에서 한글 여러 줄 제목, 좌우 방향, 형제 순서, 노트, 원본 Markdown 개행과 뷰포트를 저장·재개방한다. ② 하나의 가지를 복사한 뒤 원본이 보존되고 임의의 실행선이 생기지 않는지 확인한다. ③ 기존 DAG 예제의 두 선행 작업과 생성 프롬프트가 그대로인지 비교한다. ④ 두 종류의 창을 열고 잘못된 문서 타입과 오래된 MCP 수정 요청을 거부하는지 확인한다. ⑤ 가지 이동·삭제의 실행 취소와 한글 IME 편집을 확인한다. fluffy-mind 자체 후속 작업에도 실행 취소·CI·IME 점검이 남아 있다. [코덱 테스트][fm-store] · [Fluffy 후속 작업][fm-next] · [DAG 예제][pd-example]

**배포 범위.** fluffy-mind의 조사 커밋 루트에는 자체 LICENSE가 없고, 공통으로 사용하는 agentic-workspace에는 별도 권리 고지가 있다. 동일 소유자 아래의 두 프로젝트를 통합하는 기술 검토와, 코어를 독립 공개 패키지로 재배포할 때 정할 라이선스·제3자 고지 범위를 구분해 두는 편이 좋다. [fluffy-mind 루트][fm] · [공유 서브모듈 고지][shared-license]

[fm]: https://github.com/yoophi/fluffy-mind/tree/8003c960531b19a3bdea03794fe224794849e057
[pd]: https://github.com/yoophi/prompt-dag/tree/423fb06668baead492a083af6d5c1c068dd50b61
[shared]: https://github.com/yoophi/agentic-workspace/tree/c3aafbed7a173fd14113c1cb19f645ae97024a66
[shared-license]: https://github.com/yoophi/agentic-workspace/blob/c3aafbed7a173fd14113c1cb19f645ae97024a66/LICENSE
[fm-example]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/docs/session-summary.mindmap.json
[fm-domain]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/apps/fluffy-mind/src-tauri/src/domain/mod.rs
[fm-md]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/apps/fluffy-mind/src-tauri/src/infrastructure/markdown.rs
[fm-edit]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/apps/fluffy-mind/src/entities/mind-map/model/edit.ts
[fm-keys]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/docs/keyboard-shortcuts.md
[fm-package]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/apps/fluffy-mind/package.json
[fm-canvas]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/apps/fluffy-mind/src/entities/mind-map/ui/mind-map-canvas.tsx
[fm-yaml]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/docs/yaml-document-design.md
[fm-store]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/apps/fluffy-mind/src-tauri/src/infrastructure/mod.rs
[fm-hook]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/apps/fluffy-mind/src/features/edit-map/model/use-editor.ts
[fm-mcp]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/apps/fluffy-mind/src-tauri/src/inbound/mcp.rs
[fm-cargo]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/apps/fluffy-mind/src-tauri/Cargo.toml
[fm-layout]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/apps/fluffy-mind/src/entities/mind-map/model/layout.ts
[fm-next]: https://github.com/yoophi/fluffy-mind/blob/8003c960531b19a3bdea03794fe224794849e057/docs/next-steps.md
[pd-example]: https://github.com/yoophi/prompt-dag/blob/423fb06668baead492a083af6d5c1c068dd50b61/apps/prompt-dag/src-tauri/templates/01-feature.dag.yaml
[pd-model]: https://github.com/yoophi/prompt-dag/blob/423fb06668baead492a083af6d5c1c068dd50b61/apps/prompt-dag/src/entities/dag/model/document.ts
[pd-editor]: https://github.com/yoophi/prompt-dag/blob/423fb06668baead492a083af6d5c1c068dd50b61/apps/prompt-dag/src/pages/editor/ui/editor-page.tsx
[pd-package]: https://github.com/yoophi/prompt-dag/blob/423fb06668baead492a083af6d5c1c068dd50b61/apps/prompt-dag/package.json
[pd-store]: https://github.com/yoophi/prompt-dag/blob/423fb06668baead492a083af6d5c1c068dd50b61/apps/prompt-dag/src-tauri/src/infrastructure/document_data.rs
[pd-mcp]: https://github.com/yoophi/prompt-dag/blob/423fb06668baead492a083af6d5c1c068dd50b61/apps/prompt-dag/src-tauri/src/inbound/mcp_http.rs
[pd-cargo]: https://github.com/yoophi/prompt-dag/blob/423fb06668baead492a083af6d5c1c068dd50b61/apps/prompt-dag/src-tauri/Cargo.toml
