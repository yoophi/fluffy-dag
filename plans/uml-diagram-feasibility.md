# PromptDAG에서 그래프·시퀀스·클래스·ER 다이어그램 그리기

조사 기준은 2026년 12월 7일, PromptDAG 커밋 `423fb06`이다. 여기서 그래프는 노드와 연결선으로 관계를 표시하는 그림을 뜻한다. “class entity”는 소프트웨어의 클래스를 표현하는 UML 클래스 다이어그램과 데이터 엔터티를 표현하는 ER 다이어그램 두 경우로 살펴봤다. [OMG UML 2.5.1](https://www.omg.org/spec/UML/2.5.1) · [Mermaid 클래스](https://mermaid.js.org/syntax/classDiagram.html) · [Mermaid ER](https://mermaid.js.org/syntax/entityRelationshipDiagram.html)

**현재 앱으로 바로 그릴 수 있는 것은 작업 의존성 그래프다.** 일반 관계도도 연결 방향이 한쪽으로 흐르는 범위에서 스케치할 수 있다. UML 문서를 빨리 작성하고 공유하는 게 목적이면 Mermaid 원문 편집과 미리보기를 먼저 추가하는 편이 작다. 화면에서 클래스 속성을 추가하거나 메시지를 드래그해 순서를 바꾸려면, 각 표기법의 의미를 보존하는 편집 모델까지 필요하다. [현재 문서 모델](../apps/prompt-dag/src/entities/dag/model/document.ts) · [Mermaid 렌더링 API](https://mermaid.js.org/config/usage.html#api-usage)

## 종류별로 가능한 것과 필요한 기능

| 그리려는 것 | 현재 PromptDAG로 가능한 범위 | 직접 편집하려면 추가할 것 |
|---|---|---|
| 방향 그래프·흐름도 | 작업과 조건을 연결하고 하위 작업을 묶거나 선의 경로를 조정할 수 있다. | 관계 이름과 독립적인 선 ID를 저장하고 무방향선·자기 연결·순환·같은 두 노드 사이의 여러 관계를 허용하는 그래프 문서 모드. [현재 선 모델](../apps/prompt-dag/src/entities/dag/model/document.ts) · [Mermaid 흐름도](https://mermaid.js.org/syntax/flowchart.html) |
| UML 시퀀스 | 요청·처리·응답을 서로 다른 작업 노드로 놓으면 업무 단계는 보인다. 같은 참여자 사이에서 오간 메시지의 순서와 종류는 복원할 수 없다. | 참여자와 수직 생명선, 송신자·수신자·종류·표시 순서를 가진 독립 메시지, 자기 호출과 응답. 이후 활성 구간 및 조건·반복·병렬 프레임을 추가한다. [Mermaid 시퀀스](https://mermaid.js.org/syntax/sequenceDiagram.html) |
| UML 클래스 | 카드 제목에 클래스 이름, 본문에 속성이나 메서드를 적을 수 있다. 그룹 배경으로 모듈을 구분할 수 있다. | 이름·속성·연산 구획, 멤버 타입과 가시성, 연관·일반화·실체화·의존·집약·합성의 구분, 관계 양끝의 역할과 다중성. 예를 들어 합성은 전체 쪽에 채운 마름모를 붙인다. [현재 노드 모델](../apps/prompt-dag/src/entities/dag/model/document.ts) · [Mermaid 클래스 관계](https://mermaid.js.org/syntax/classDiagram.html#defining-relationship) |
| ER 엔터티 관계도 | 엔터티 이름과 필드를 텍스트로 배치할 수 있다. | 엔터티·속성·자료형·키(PK/FK/UK), 관계 이름과 양끝의 최소·최대 개수, 식별·비식별 관계와 까마귀발 표기. 예를 들어 고객 한 명에 주문이 0개 이상이고 각 주문의 고객은 정확히 1명이라는 규칙을 저장한다. [Mermaid ER](https://mermaid.js.org/syntax/entityRelationshipDiagram.html) |

## 선을 더 그리는 것만으로 해결되지 않는 이유

편집기에서 연결선을 식별할 때 출발·도착 노드 ID를 사용한다. Rust 검증기는 같은 방향의 노드 쌍을 한 번만 허용하며, 조건 노드의 명시적 되돌이 분기를 제외한 순환을 거부한다. 메모와 텍스트 노드는 선의 끝점으로 쓸 수 없다. 배경의 구성원 목록은 함께 선택하고 이동할 오브젝트를 지정한다. 현재 문서에서 실행 프롬프트의 단계 순서는 그래프를 위상 정렬해 만든다. 따라서 관계·메시지에 맞는 검증 규칙을 별도로 두어야 기존 실행 순서가 보존된다. [선 ID와 프롬프트 합성](../apps/prompt-dag/src/entities/dag/model/document.ts) · [Rust 문서 검증](../apps/prompt-dag/src-tauri/src/domain/mod.rs) · [그룹 규칙](../plugins/claude/skills/prompt-dag/SKILL.md)

설치본의 임시 인스턴스에서도 MCP `set_dag`로 확인했다. 작업 A와 B 사이에 A→B를 하나 넣은 문서는 열렸다. A→B를 두 번 넣으면 중복 연결 오류, A→B와 B→A를 같이 넣거나 일반 작업 A에 A→A를 넣으면 순환 오류가 반환됐다. [검증 규칙](../apps/prompt-dag/src-tauri/src/domain/mod.rs)

예를 들어 주문 제출을 그릴 때, 클라이언트에서 API로 두 번 보낸 요청에는 각각의 메시지 ID가 필요하다. 같은 두 참여자가 유지되더라도 위아래 순서를 바꾸면 다른 상호작용이 된다. 다음 Mermaid 예시는 필요한 표현을 보여준다. [Mermaid 메시지와 활성 구간](https://mermaid.js.org/syntax/sequenceDiagram.html)

```mermaid
sequenceDiagram
    participant C as 클라이언트
    participant A as 주문 API
    C->>A: 주문 제출
    A->>A: 재고 확인
    A-->>C: 재시도 요청
    C->>A: 주문 다시 제출
```

## 단계별 확장 제안

1. **원문 편집과 미리보기.** 다이어그램 문서를 열어 `flowchart`, `sequenceDiagram`, `classDiagram`, `erDiagram` 중 하나를 작성하고, 번들에 포함한 Mermaid로 구문 검사와 SVG 렌더링을 수행한다. 원문을 저장의 기준으로 삼아 주석·선언 순서·편집 중 오류를 보존하고, 화면에는 마지막으로 성공한 그림과 현재 오류를 보여준다. MCP에서는 문서 ID와 버전을 확인해 원문을 읽고 수정한다. Mermaid의 공개 `parse` 결과는 문법과 다이어그램 종류를, `render` 결과는 SVG를 제공한다. 캔버스 좌표와 의미 요소를 양방향으로 저장하려면 별도 변환 설계가 필요하다. [Mermaid API](https://mermaid.js.org/config/usage.html) · [기존 MCP 문서 수정 규약](../plugins/claude/skills/prompt-dag/SKILL.md)
2. **그래프·클래스·ER 직접 편집.** 문서에 종류를 지정하고 기존 v2 파일은 작업 DAG로 연다. 노드·관계의 의미와 화면 좌표·경로를 구분해 저장한다. 기존 팬·확대·선택·그룹은 재사용하고 클래스 멤버 편집, ER 키 편집, 관계 종류·끝 장식·다중성 편집을 인스펙터에 추가한다. React Flow의 사용자 정의 노드와 선으로 카드와 표기 기호를 구현할 수 있다. MCP의 부분 수정도 관계 ID를 받도록 설계해야 같은 두 요소 사이의 관계 중 하나만 바꿀 수 있다. [React Flow 사용자 정의 노드](https://reactflow.dev/learn/customization/custom-nodes) · [사용자 정의 선](https://reactflow.dev/learn/customization/custom-edges) · [기존 MCP 구현](../apps/prompt-dag/src-tauri/src/inbound/mcp_http.rs)
3. **시퀀스 직접 편집.** 참여자의 가로 순서와 메시지 이벤트의 세로 순서를 저장한다. 참여자를 옆으로 옮겨도 발신자와 수신자가 유지되고, 메시지를 위아래로 옮기면 해당 이벤트 순서가 바뀌게 한다. 조건 분기와 병렬 흐름을 지원할 때는 프레임·피연산 구간의 소속도 저장한다. 같은 문서 안에서 시퀀스를 다른 그림과 연결하려면 이후 참여자와 클래스 ID 사이의 참조를 추가할 수 있다. [Mermaid 시퀀스 문법](https://mermaid.js.org/syntax/sequenceDiagram.html) · [OMG UML 명세](https://www.omg.org/spec/UML/2.5.1/PDF)
4. **외부 UML 도구 교환이 목표일 때.** 지원할 UML 요소와 교환 대상 도구부터 정한다. 모델 교환에는 UML 메타모델·XMI 매핑을, 배치 교환까지 원하면 UML Diagram Interchange와 상대 도구의 구현을 검토한다. 첫 버전에서 필요한 결과가 사람이 읽는 설계 그림이라면 SVG 내보내기와 Mermaid 원문만으로도 별도의 완료 기준을 세울 수 있다. [OMG 규범 문서 및 기계 판독 모델](https://www.omg.org/spec/UML/2.5.1)

**권장 검증 예시.** 기존 v2 샘플을 열고 저장했을 때 실행 프롬프트가 동일한지, 시퀀스의 두 번째 주문만 이동할 수 있는지, 같은 두 클래스 사이의 관계 하나만 삭제할 수 있는지 확인한다. ER은 고객–주문의 양끝 개수와 키 표시가 저장·다시 열기·MCP 조회 후에도 같은지를 본다. 시각적 편집과 Mermaid 가져오기를 함께 제공한다면 지원하는 문법별 왕복 테스트를 두고, 변환 범위를 벗어난 원문도 그대로 보관하는 방식을 권한다.
