# Creative DNA · Thiết kế và phạm vi triển khai

**Đã triển khai các mốc 1–6** · Emotion Studio cho macOS · 23/12/2026

Mục tiêu là để người dùng mô tả cách họ muốn kể chuyện một lần, thử trên một tình huống cụ thể và dùng lại qua nhiều dự án. Họ có thể bắt đầu từ một câu. Khi nhu cầu thay đổi, họ có thể nhờ agent bổ sung cách làm cho một thị trường, một series hoặc một loại video mà vẫn giữ nguyên các bản đã duyệt.

Mở [Creative DNA](../../crates/app/src/ui/dna/mod.rs) từ thanh bên. Xem [hướng dẫn sử dụng](../../README.md#creative-dna) để biết tên các nút và giới hạn của bản hiện tại. Các ví dụ hội thoại và bố cục bên dưới mô tả trải nghiệm mong muốn. Câu trả lời phụ thuộc vào agent được chọn.

| Mốc | Phạm vi đã triển khai |
| --- | --- |
| 1 | [Thư viện](../../crates/library/src/dna/mod.rs) lưu nhóm và quy tắc tùy ý, nháp, phiên bản, điều kiện và các tình huống thử. |
| 2 | [Chat DNA](../../crates/app/src/dna_chat.rs) tách khỏi dự án. [Emotion, Claude và Codex](../../crates/agent/src/writing.rs) có chế độ chỉ nhận văn bản. Antigravity chỉ có trong Editor. Người dùng xem dữ liệu gửi, duyệt đề xuất từng phần và lưu phiên bản riêng. |
| 3 | [Editor](../../crates/app/src/dna_editor.rs) gắn một phiên bản cho từng lượt và lưu nội dung quy tắc đã chọn cùng yêu cầu. |
| 4 | Có thể ghim từ Home hoặc Editor, đặt ngoại lệ, lấy thông tin từ timeline, tạo biến thể và so sánh các bản nháp với nhiều tình huống. |
| 5 | [Phân tích video tại máy](../../crates/app/src/dna/video.rs) dùng FFmpeg để ước tính nhịp cắt và màu từ 4 mẫu mỗi giây trong tối đa 5 phút đầu. Người dùng kiểm tra dự án trong Sources và có thể duyệt sửa màu, cỡ chữ, âm lượng của clip trọn vẹn trên track mở khóa. Các nhận xét định tính cần người xem xét. |
| 6 | [Gợi ý từ lần chỉnh tay](../../crates/app/src/dna/references.rs) chỉ hoạt động khi bật cho DNA đang ghim. Hỗ trợ màu, cỡ chữ, âm lượng và tỉ lệ khung hình. Người dùng chọn và duyệt trước khi đưa vào nháp. |

Dữ liệu nằm trong thư viện cục bộ. Không thay đổi định dạng dự án. Phân tích video không có bước gửi tệp ra ngoài hay gọi dịch vụ tính phí. Văn bản đã duyệt trong Chat được xử lý bởi CLI mà người dùng chọn. Áp dụng mức L4 theo [quy trình xác minh](../verification.md).

## 1. Trải nghiệm tạo và dùng lại DNA

Một nhà sáng tạo mở **Creative DNA → New Creative DNA** và nhắn bằng tiếng Việt.

> Tôi làm video nấu ăn không lời. Giữ tiếng bếp thật. Luôn cho thấy độ sánh trước khi tắt bếp. Bản dọc cần thấy cả hai tay.

Agent tạo nháp ba quy tắc. Một quy tắc thuộc nhóm do agent tự đặt là **Dấu hiệu món đã chín**. Người dùng có thể đổi tên, sửa điều kiện hoặc bỏ từng đề xuất ngay trên thẻ. Họ nhắn tiếp “Chỉ áp dụng độ sánh cho các món sốt” rồi thử với hai yêu cầu khác nhau.

| Thử với cùng DNA | Kết quả người dùng cần thấy trước khi lưu |
| --- | --- |
| Sốt tiêu, video dọc | Giữ tiếng bếp, có cảnh nhấc thìa cho thấy độ sánh, bố cục thấy hai tay |
| Bánh mì, video ngang | Giữ tiếng bếp. Hai quy tắc còn lại được bỏ qua kèm lý do |

**Try a brief** hiển thị các quy tắc khớp bằng logic của app. Khi người dùng yêu cầu, agent viết thêm một đoạn kịch bản hoặc danh sách cảnh minh họa. Phân biệt rõ minh họa bằng văn bản với kết quả dựng thật. Sau **Save version**, người dùng chọn DNA qua `@` trong Chat của dự án, xem nội dung sẽ gửi rồi nhờ agent dựng cảnh. Đây là vòng sử dụng tối thiểu trước khi đầu tư vào phân tích video.

### Các điểm vào

| Nơi | Hành động và kết quả |
| --- | --- |
| Sidebar → Creative DNA | Tìm theo tên, thẻ, ngôn ngữ hoặc nội dung. Tạo mới, mở lại bản nháp, nhân bản hoặc lưu trữ. Tạo thủ công khi chưa cài agent. |
| Trong một DNA | Mở Chat cạnh các quy tắc. Chọn một nhóm rồi nhắn “Rút gọn phần này”, ghim quy tắc cần giữ, so sánh trước/sau và lưu phần đã chọn. |
| Project Chat → `@` → Creative DNA | Thẻ tên và phiên bản áp dụng cho một yêu cầu. Mở thẻ để xem, đổi, gỡ hoặc chọn **Use for this project** khi hỗ trợ ghim. |
| Home → Make it | Chọn DNA tùy ý cạnh ô mô tả. Ghim đúng bản đã chọn trước khi gửi tin đầu tiên. Nếu thiếu agent, giữ cả mô tả và lựa chọn. |
| Project → Save as Creative DNA | Chọn cả dự án hoặc một vùng, xem dữ liệu sẽ trích xuất rồi tạo bản nháp mới hoặc đề xuất cập nhật DNA có sẵn. |

### Bố cục đề xuất khi mở một DNA

```text
Kitchen stories     v3 · Draft             Try a brief    Save version
─────────────────────────────────────────────────────────────────────
Rules     References     History        │ Chat                 Agent ▾
                                        │
Sound                       1 rule      │ Use real kitchen sounds.
  Keep natural kitchen sounds           │ Show thickness only for sauces.
                                        │
Cooking cues                1 rule      │ Proposed changes
  Show thickness before turning off     │   + 1 group    ~ 1 condition
  Applies to   Sauce                    │   Review changes     Discard
                                        │
Framing                     1 rule      │ Ask about this DNA…
  Keep both hands in view · Vertical    │ +    @    #            Send
+ Add group                             │
```

Trên cửa sổ 860 × 560, chuyển giữa **Rules**, **Chat** và **Review** trong một vùng. Giữ vị trí cuộn, nháp và thẻ đang chọn. Khi có đề xuất, hiển thị số thay đổi trên Review. Esc đóng menu hoặc bảng đang mở trước khi rời trang. Dùng Rune Kit, biểu tượng Phosphor, nhãn tiếng Anh dạng câu, bàn phím và tên truy cập đầy đủ.

## 2. Agent làm gì thay người dùng

| Người dùng nói | Agent và Studio thực hiện | Điểm người dùng kiểm soát |
| --- | --- | --- |
| “Tạo phong cách từ mô tả này” | Tách ý, đặt tên nhóm, tạo ví dụ đúng và sai, nêu giả định. Chỉ hỏi khi câu trả lời làm thay đổi kết quả đáng kể. | Sửa trực tiếp, duyệt từng mục hoặc duyệt cả nhóm. |
| “Dọn lại các quy tắc bị trùng” | So sánh nội dung và phạm vi, đề xuất gộp, chỉ ra ngoại lệ có thể bị mất. | Xem thay đổi và nguyên văn nguồn. Mục ghim cần mở khóa trước khi sửa. |
| “Giữ phong cách chính, làm bản dành cho người xem Nhật” | Tạo biến thể, kế thừa bản gốc đã chọn. Đề xuất khác biệt về lời dẫn, chữ, nhịp dựa trên brief và ví dụ người dùng cung cấp. | Xem cạnh nhau. Có thể dùng tiếng Việt để điều khiển và xuất nội dung tiếng Nhật. |
| “Học nhịp cắt của hai video này, bỏ qua màu sắc” | Chỉ phân tích nguồn và thuộc tính được chọn. Tách quan sát đo được khỏi nhận định của agent, dẫn về đoạn thời gian tương ứng. | Người dùng xem bằng chứng, chọn quy tắc có ích và có thể gỡ nguồn. |
| “Kiểm tra tập này có đúng phong cách không” | Từ Project Chat, đối chiếu vùng được chọn với phiên bản DNA. Trả danh sách sai lệch, mốc thời gian và mục chưa đủ dữ kiện. | Chọn lỗi muốn sửa trong dự án. Thay đổi DNA là thao tác riêng. |
| “Từ nay hãy giữ khoảng lặng sau câu hỏi” | Đề xuất lưu bài học vào DNA đang chọn, kèm ví dụ và phạm vi. | **This request**, **This project** hoặc **Save to DNA**. |

Chat hỗ trợ hỏi đáp mà không sửa, cập nhật bản nháp liên tiếp, xem tiến độ theo công việc, dừng và tiếp tục từ kết quả đã có. Agent tự chọn công cụ phù hợp. `@` chọn nguồn, `#` gợi ý mục tiêu theo ngữ cảnh như **Refine style** hoặc **Compare references** khi đã hỗ trợ. Giữ `/tools` và **+ → Tools** cho thao tác thủ công trong Editor. Không thêm từng loại quy tắc, ngành nghề hay nhà cung cấp vào menu `#`.

**Tự động hóa theo mức độ người dùng muốn.** Ban đầu, agent làm trọn yêu cầu trong bản nháp. Người dùng lưu phiên bản một lần sau khi xem kết quả. Về sau, cho phép bật riêng việc gợi ý bài học sau khi người dùng chấp nhận hoặc sửa một kết quả trong dự án có ghim DNA. Chỉ dùng tín hiệu được cho phép, cho xem lý do, có thể bỏ qua, tắt hoặc xóa. Một yêu cầu “chỉ lần này” bị loại khỏi gợi ý. Không tự gửi thêm lượt cho agent hoặc dịch vụ có phí từ sự kiện sửa.

**Ví dụ một yêu cầu nhiều bước ở mốc 5.** Người dùng nhắn “Tạo bản 15 giây và 60 giây cho kênh của tôi, giữ giọng kể, thử cả hai với ba đề bài này”. Agent đề xuất hai biến thể cùng trỏ đến bản gốc, chạy sáu lượt kiểm tra điều kiện cục bộ và hiển thị bảng so sánh. Mỗi ô cho biết quy tắc nào thay đổi hoặc còn thiếu dữ kiện. Người dùng có thể yêu cầu sửa riêng một ô, lưu một biến thể và bỏ biến thể còn lại. Chỉ tạo bản dựng khi có yêu cầu riêng trong Editor.

## 3. Mô hình mở và cách áp dụng

### Dữ liệu cần ổn định

- **Hồ sơ** có ID ổn định, tên tự do, mô tả, thẻ, ngôn ngữ mặc định tùy chọn, bản đang dùng và nháp. Cho phép trùng tên, phân biệt bằng phiên bản và mô tả.
- **Nhóm** có ID, tiêu đề tùy chỉnh, thứ tự và các mục. Người dùng và agent đều có thể thêm, gộp, tách, đổi tên, ẩn hoặc xóa. Hình ảnh, màu, chữ, tham chiếu, bài học, kể chuyện, nhịp dựng, âm thanh và cảm xúc chỉ là gợi ý khởi đầu. Mở một hồ sơ trống không sinh các nhóm rỗng.
- **Quy tắc** có ID, hướng dẫn bằng ngôn ngữ tự nhiên, mức ưu tiên, trạng thái bật, điều kiện tùy chọn, nguồn và ví dụ. Cờ khóa chỉnh sửa độc lập với độ ưu tiên. Giá trị có cấu trúc như số kèm đơn vị, khoảng, màu hoặc danh sách giúp app kiểm tra được khi có hỗ trợ. Văn bản tự do luôn dùng được.
- **Bối cảnh** gồm những gì đã biết về đầu ra như ngôn ngữ, tỉ lệ khung hình, thời lượng và nhãn do người dùng định nghĩa. Nhãn như `dish=sauce` có thể thêm ngay trong Chat hoặc Try a brief. Agent đề xuất nhãn từ brief, người dùng có thể sửa. Điều kiện hỗ trợ so khớp, thuộc tập và khoảng giá trị. Không thực thi mã do người dùng hoặc agent cung cấp.
- **Nguồn** ghi xuất xứ từng đề xuất, có thể là người dùng, lần chỉnh sửa được chọn, quy tắc gốc, vùng dự án hoặc mốc trong video. Giữ riêng dữ liệu tham chiếu và nội dung đã duyệt. Có thể xóa nguồn mà vẫn giữ quy tắc đã chấp nhận.

Ví dụ minh họa một quy tắc cho ngành ẩm thực. Cấu trúc tệp lưu trên đĩa do module `dna` của Library quy định.

```json
{
  "id": "r17",
  "groupId": "g4",
  "instruction": "Show the sauce coating a spoon before turning off the heat.",
  "when": [{"key": "dish", "op": "eq", "value": "sauce"}],
  "priority": "prefer",
  "enabled": true,
  "source": {"kind": "user"}
}
```

### Cùng một cách chọn quy tắc cho thử nghiệm và gửi thật

1. Chọn bản ghim của dự án hoặc DNA gắn cho riêng tin hiện tại. Hiện rõ bản đang dùng. Giai đoạn đầu dùng một DNA cho mỗi lượt. Khi có nhu cầu phối hợp, cho phép chọn nhiều bộ quy tắc với thứ tự minh bạch.
2. Lọc mục đang bật theo bối cảnh. Thiếu thông tin thì đánh dấu **Needs context** và hiển thị chỗ bổ sung. Một quy tắc chưa xác định phạm vi sẽ không được báo là đã áp dụng.
3. Ưu tiên yêu cầu cụ thể của lượt hiện tại, sau đó ngoại lệ của dự án, biến thể và bản gốc. Với hai giá trị bắt buộc xung đột, hoặc yêu cầu trái một quy tắc bắt buộc, hiển thị lựa chọn phạm vi trước khi dùng. App so sánh được các giá trị có cấu trúc. Agent chỉ có thể cảnh báo về mâu thuẫn ngữ nghĩa. Quyền, khóa track và giới hạn chi phí luôn độc lập với DNA.
4. Hiện **What will be sent** gồm bản, mục phù hợp, nguồn được phép và lý do bỏ qua. Giữ ID cùng văn bản chính xác được gửi cho từng yêu cầu. Nếu nội dung quá dài, ưu tiên phần bắt buộc, báo phần bị lược và cho phép thu hẹp. Thiếu chỗ cho phần bắt buộc thì yêu cầu chọn lại.
5. Kiểm tra kết quả theo khả năng thực tế. Ví dụ số dòng phụ đề có thể đo từ bố cục đã dựng khi có bộ kiểm tra. “Ấm áp” cần nhận xét và ví dụ cho người dùng đánh giá. Báo riêng **đã gửi**, **đã kiểm tra**, **cần xem lại**.

### Mở rộng cho nhiều thị trường và quy mô sử dụng

- Tách ngôn ngữ chat, ngôn ngữ lưu quy tắc và ngôn ngữ video. Giữ văn bản gốc, tên riêng, đơn vị và bản dịch đã duyệt. Dùng thẻ ngôn ngữ BCP 47 khi biết, cho phép nhiều ngôn ngữ trong một hồ sơ. Không suy diễn gu sáng tạo từ quốc gia.
- Tách nhãn giao diện khỏi ID. Kiểm tra Unicode, tìm có hoặc không dấu, bộ gõ đang ghép chữ, tên dài, chữ Nhật, chữ Ả Rập xen chữ Latin và font dự phòng. Báo rõ giới hạn của Rune hoặc renderer qua kết quả kiểm tra thực tế. Dịch toàn bộ app là phạm vi riêng.
- Cá nhân có thể giữ một quy tắc. Một studio có thể tìm nhiều DNA theo khách hàng và series. Biến thể ghim một phiên bản gốc và lưu phần thay đổi, xem khác biệt trước khi nhận bản gốc mới, chặn vòng kế thừa. Có thể tách thành hồ sơ độc lập.
- Chỉ đọc tóm tắt khi mở thư viện, tải chi tiết và media theo nhu cầu. Lọc theo bối cảnh trước khi tạo prompt. Phân tích nguồn ở nền, cho phép hủy, dùng lại kết quả cùng nội dung và phiên bản bộ phân tích trong phạm vi được phép. Đo thời gian tìm, bộ nhớ và độ dài prompt với 1, 100 và 1.000 hồ sơ mẫu. Các mốc này dùng để kiểm thử.

## 4. Kiến trúc và giới hạn quyền

| Thành phần hiện có | Thay đổi đề xuất |
| --- | --- |
| [Library](../../crates/library/src/lib.rs) | Tạo module `dna` quản lý hồ sơ, phiên bản, kiểm tra điều kiện, thay đổi và lưu file. Dùng `<library>/.creative-dna/<id>/` ngoài thư mục từng project. Tách nháp, lịch sử Chat, nguồn, phiên bản đã lưu và dữ liệu tạo lại được. |
| [Trang Studio](../../crates/app/src/ui/mod.rs) và [điều hướng](../../crates/app/src/page_actions.rs) | Thay trang giới thiệu bằng danh sách và màn hình chi tiết có trạng thái riêng. Tái sử dụng bộ chọn agent, model, ô nhập và cách hiển thị sự kiện. Đưa xử lý bàn phím của DNA trước thao tác Esc mặc định. |
| [Chat](../../crates/app/src/chat_actions.rs) và [agent](../../crates/agent/src/lib.rs) | Tách đích chạy `Project` và `CreativeDna` trước khi khởi tạo lượt. Dùng lại `Turn`, `Run`, `Event`. Phân biệt hàng chờ, lịch sử và phiên theo đích, ID, hội thoại và agent. Kiểm tra từng adapter Claude, Codex, Antigravity. |
| [Picker](../../crates/app/src/chat_picker.rs), [request](../../crates/app/src/request.rs) và [Home](../../crates/app/src/ui/home.rs) | Gắn thẻ DNA theo ID, chụp phiên bản và nội dung đã chọn khi gửi như với vùng chọn và playhead. `start_idea` truyền lựa chọn trước `send`. Đọc được tin cũ. Nếu tin chờ có DNA khác nhau, báo trước khi tách lượt, giữ thứ tự và xét quyền riêng từng lượt. Một lần Allow once chỉ cho phép một lượt. |
| [Cầu nối dịch vụ AI](../../crates/app/src/ai/bridge.rs) và [runtime](../ai-providers.md) | Cầu nối hiện gắn với dự án. Chat DNA ban đầu chỉ trao đổi văn bản và đề xuất. Mở tác vụ phân tích chuyên biệt sau khi có kiểm tra đích, khả năng, quyền gửi dữ liệu và hạn mức. |

### Luồng tạo và duyệt

1. Studio chuẩn bị thư mục tạm riêng cho lượt DNA, chỉ cung cấp nội dung đã chọn và nơi ghi đề xuất. Không gắn `project.json`, công cụ sửa dự án, theo dõi file dự án hay cầu nối tạo nội dung trả phí của Editor. Không lấy quyền tin cậy từ project đang mở. Hiển thị agent và dữ liệu gửi mỗi lượt. Dữ liệu lưu trên máy vẫn có thể được chuyển tới dịch vụ của CLI khi người dùng gửi.
2. Giữ kiểm tra quyền CLI. Thư mục làm việc tự nó không đảm bảo cách ly. Kiểm tra quyền đọc, ghi và lệnh thực tế của từng adapter. Chỉ bật đường chạy đáp ứng phạm vi đã công bố. Thiếu khả năng thì giữ bản nháp và cho phép sửa tay. Tách phiên khi đổi phạm vi hoặc thu hồi nguồn để tránh dùng lại ngữ cảnh cũ.
3. Agent trả lời bằng văn bản hoặc tạo đề xuất gồm ID hồ sơ, phiên bản nền, mã nháp, ID thao tác và các thay đổi có cấu trúc. Studio chỉ nhận thao tác hợp lệ như thêm nhóm, cập nhật mục hoặc sắp xếp. Kiểm tra ID, đường dẫn, kích thước, quan hệ phụ thuộc và phiên bản. Xem văn bản trong nguồn là dữ liệu. Không chạy lệnh nhúng hoặc cấp quyền qua quy tắc.
4. Studio hiển thị khác biệt. Người dùng chấp nhận một phần có đủ phụ thuộc, sửa tiếp hoặc hủy. Nếu bản nền đã đổi, cho so sánh lại. Loại bỏ kết quả đến trễ sau khi dừng. Ghi phiên bản mới một lần cho cùng thao tác. Khôi phục bản cũ tạo một phiên bản mới.
5. **Use in project** chuyển có chủ đích sang Project Chat kèm thẻ. Chỉ luồng Editor được sửa timeline qua `Edit` và `History`. Tôn trọng `Studio::locked`, track khóa, một bước undo cho nhóm sửa đã duyệt và giữ tài sản để hoàn tác. Khi đọc dự án từ đĩa phải lưu và đợi `Saver` ghi xong.

**Giới hạn một lượt trong Editor.** Khi đổi hay gỡ DNA, khởi tạo ngữ cảnh agent mới nếu phiên cũ chứa hướng dẫn đã hết hiệu lực. Lọc phần lịch sử chuyển tiếp qua `catch_up` và bản tóm tắt. Giữ hội thoại hiển thị cho người dùng. Gỡ thẻ không hoàn tác những clip đã dựng. Kiểm tra cả lượt không có DNA ngay sau một lượt có DNA.

### Phục hồi, riêng tư và tương thích

- Ghi phiên bản bất biến trước, thay con trỏ hiện hành bằng thao tác nguyên tử sau khi kiểm tra ghi thành công. Nếu lỗi hoặc hết dung lượng, giữ bản trước và cho thử lưu lại. Tách lịch sử bản nháp khỏi undo của video. Khởi động lại chỉ khôi phục công việc đang chờ xem xét.
- Đề xuất giữ liên kết project với phiên bản DNA trong thư viện cục bộ theo ID dự án, tách khỏi `project.json`. Ghim giữ nguyên bản khi mở lại. Lưu trữ DNA vẫn cho dự án đã ghim đọc bản đó. Khi xóa hẳn, cho xem các dự án bị ảnh hưởng, gỡ liên kết và vô hiệu hóa lượt chưa gửi liên quan. Giải thích riêng phạm vi dữ liệu còn trong tin đã gửi và dịch vụ bên ngoài.
- Dự án cũ, bản nhập và bản sao mặc định không gắn DNA hoặc kế thừa quyền. Cho phép chọn ghim lại trên bản sao. Phiên bản lạ mở ở chế độ an toàn, giữ nguyên dữ liệu chưa hiểu. Nếu sau này cần sửa định dạng project, bổ sung fixture, cập nhật [hợp đồng project](../../crates/library/project-template/AGENTS.md) và xét tăng `VERSION` theo khả năng đọc của bản cũ.
- Với nguồn video, chỉ phân tích tệp hoặc vùng được chọn. Đo thuộc tính cục bộ khi có thể. Ví dụ thời lượng clip trên timeline là dữ liệu trực tiếp, còn ranh giới cảnh từ video phẳng là ước tính. Nếu thiếu khả năng, nêu chính xác phần chưa phân tích. Muốn gửi media ra ngoài phải cho xem đích, dữ liệu, phạm vi và chi phí biết được trước khi duyệt. Không ghi khóa vào prompt hoặc nhật ký. Timeout sau khi gửi có thể đã tính phí, giữ trạng thái chưa rõ và không tự gửi lại.

## 5. Trình tự giao hàng

Các mốc được sắp theo phụ thuộc. Chỉ mở giao diện cho tính năng đã chạy được. Mỗi hàng có thể chia thành các PR nhỏ và kiểm thử riêng.

| Mốc | Việc triển khai | Điều kiện kết thúc |
| --- | --- | --- |
| 1 · Hồ sơ mở | Mô hình, lưu nháp, phiên bản, chỉnh sửa tay, điều kiện và Try a brief. Thử song song phạm vi CLI bằng agent giả. | Tạo được quy tắc ngành mới không sửa mã. Hai brief món ăn cho kết quả khác nhau. Khởi động lại, sửa và khôi phục được. |
| 2 · Chat trong DNA | Sau 1. Tách đích chạy, lựa chọn agent, hội thoại nhiều lượt, dừng, đề xuất và duyệt từng phần. | Từ mô tả tạo được DNA, sửa qua hai lượt. Duyệt một phần, giữ bản đã lưu khi hủy. Dự án đang mở giữ nguyên. |
| 3 · Dùng trong Editor | Sau 2. `@DNA` một lượt, xem ngữ cảnh, kiểm thử hàng chờ và kết quả dựng. | Tạo và dùng lại cùng DNA ở hai dự án. Gửi yêu cầu trên clip thật trong dự án tạm, xem khung hình, undo. Tin tiếp theo không gắn DNA giữ hành vi cũ. **Mốc phát hành thử đầu tiên.** |
| 4 · Dùng lâu dài | Sau 3. Home, ghim dự án, ngoại lệ, Save as Creative DNA từ timeline, tìm kiếm, nhân bản, biến thể theo thị trường. | Dự án ghim v1 vẫn dùng v1 sau khi có v2. Biến thể Nhật giữ phần chung, đổi phần riêng và so sánh được trước khi cập nhật. |
| 5 · Tham chiếu và đánh giá | Sau 3, dùng chung mô hình nguồn với 4. Đọc có chọn lọc dự án và video tham chiếu, so sánh, xem bằng chứng, kiểm tra bản dựng. | So sánh hai nguồn, chọn riêng nhịp dựng. Mọi nhận định có nguồn hoặc nhãn suy đoán. Hủy giữa chừng, thiếu file, thiếu model và từ chối upload đều an toàn. |
| 6 · Học có kiểm soát | Sau 4–5. Gợi ý từ sửa đổi được phép, nhận biết ngoại lệ, gộp trùng, lưu phạm vi và kiểm tra lại với các brief đã lưu. | Một chỉnh sửa nhất thời không lan sang dự án khác. Bài học được duyệt có hiệu lực ở phiên bản mới, giải thích được và có thể thu hồi. |

Đồng bộ nhóm qua cloud, chợ chia sẻ và huấn luyện model riêng có thể quyết định sau khi có dữ liệu sử dụng. Bản đầu hoạt động độc lập với tiến độ Brand kits. Khi tích hợp, kit cung cấp tài sản và quy chuẩn thương hiệu, DNA mô tả cách dùng theo ngữ cảnh. Xung đột cần hiển thị cho người dùng.

## 6. Nghiệm thu và đánh giá

Bảng sau là tiêu chí nghiệm thu cho từng mốc, gồm cả trường hợp cần xác minh bằng tay hoặc khi có dịch vụ bổ sung. Xem [quy tắc sản phẩm](../product/rules.md) và [các kịch bản Rune tự động](../../tests/ui/README.md) để đối chiếu bằng chứng hiện có.

| Trạng thái ban đầu | Thao tác | Kết quả quan sát được | Bằng chứng cần lưu |
| --- | --- | --- | --- |
| Hồ sơ trống, chưa cài CLI | Thêm nhóm tùy ý, đổi tên, mở lại, thử với nhãn thiếu và nhãn khớp | Nội dung nguyên vẹn, báo thiếu dữ kiện đúng mục, sửa tay vẫn dùng được | Unit và round-trip của library |
| Đang mở dự án đã tin cậy | Gửi tin DNA, đổi agent hoặc dừng rồi nhận kết quả muộn | Không tự dùng quyền hoặc phiên của dự án. Không thay đổi project, bản đã lưu hoặc ngân sách | Agent giả, so sánh file và nhật ký. CHAT-01/02, AI-01 |
| Agent trả nháp cũ, đường dẫn ngoài phạm vi hoặc thay đổi phụ thuộc lẫn nhau | Sửa tay song song, chỉ duyệt một phần | Từ chối thao tác sai, không mất bản người dùng vừa sửa | Kiểm thử hợp đồng và phục hồi sau lỗi ghi |
| Tin ghim v1 còn chờ | Đổi DNA sang v2, đổi playhead, thu hồi trust hoặc gỡ quyền nguồn | Dùng đúng bản và vùng đã chụp khi còn quyền. Nếu quyền bị thu hồi, trả về chờ duyệt | Kiểm thử lưu và mở lại hàng chờ, Allow once, CHAT-01/02 |
| Project Chat vừa dùng một DNA cho một tin | Gửi tin tiếp theo không gắn DNA, sau đó đổi agent | Không có quy tắc hết hạn trong prompt, phiên tiếp tục hay lịch sử gửi lại. Không tự sửa lại clip cũ | Ghi nhận đầu vào bằng agent giả, CHAT-02 |
| Dự án cũ hoặc có track khóa | Áp dụng thay đổi rồi undo, thử thao tác trên track khóa | Track khóa nguyên vẹn, undo khôi phục dự án, mở lại được bản cũ | Fixture, kiểm tra khung hình và lịch sử. PRJ-01, TL-01/03, VIDEO-01 |
| Nội dung đa ngôn ngữ, cửa sổ 860 × 560 | Dùng bộ gõ, tìm, chọn bằng phím, cuộn tới quy tắc cuối, mở Review | Không gửi khi đang ghép chữ, không mất focus, nút duyệt luôn tới được | Rune scenario và kiểm tra trực quan. UI-01 |
| Tác vụ phân tích có phí | Thiếu khóa, từ chối, timeout sau gửi rồi khởi động lại | Chặn gửi khi thiếu quyền, không phát lại, giữ hạn mức đúng trạng thái | Provider mô phỏng, AI-01/03 |

Chạy `cargo xtask verify --plan` và `cargo xtask verify` cho từng thay đổi. Bổ sung `--ai`, `--ui` và `--render` theo phần chưa được chọn. Dùng dự án tạm, tách `EMOTION_STUDIO_LIBRARY` và `RUNE_PREFS_DIR`, mô phỏng provider. Rà soát độc lập trước phát hành L4. Ghi riêng kết quả CLI thật từng agent, giới hạn chữ và bằng chứng khung hình. Test giả lập chỉ xác nhận luồng tích hợp.

**Đánh giá bản thử** bằng các phiên dùng thử có đồng ý, không thu nội dung riêng tư. Đo thời gian từ tạo nháp đến lần đầu dùng trong dự án, tỷ lệ người dùng gắn lại cùng DNA vào dự án thứ hai trong 14 ngày trên số đã dùng lần đầu và có đủ 14 ngày quan sát, cùng số lần phải nhắc lại một quy tắc đã lưu trên mỗi video. So sánh với cùng brief làm thủ công. Nếu người dùng vẫn phải nhắc lại, kiểm tra riêng bước chọn quy tắc, nội dung đã gửi và đầu ra agent trước khi mở rộng tự động hóa.

**Phạm vi cần xác minh thêm trước khi phát hành rộng** gồm chất lượng đề xuất với tài khoản Claude và Codex thật, sai số ước tính nhịp cắt trên video thực tế và chữ hai chiều từ bộ gõ tới khung hình xuất. Kiểm thử CLI mô phỏng xác minh quy trình gửi và duyệt. Kịch bản nhập văn bản đa ngôn ngữ chỉ xác minh dữ liệu đã lưu và các thao tác trên giao diện.
