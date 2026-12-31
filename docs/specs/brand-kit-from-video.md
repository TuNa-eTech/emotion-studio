# Tạo Brand Kit từ video bằng skill `brand-kit-from-video`

**31/12/2026 · Đã triển khai Phase 1 và 2 để thử ngoại tuyến.** Skill phân loại vai trò trên ảnh đã duyệt. Studio có thư viện đọc đoạn video cục bộ, chọn mẫu, đo lại vùng ảnh và dựng thử chữ. [Chạy bản thử](#thử-phase-2-trên-máy) bằng Cargo. Nút **From video**, gọi model, gửi từ Chat và lưu kit từ video thuộc các giai đoạn tiếp theo.

> “Tạo Brand Kit cho kênh Mây từ @review.mp4. Giữ kiểu phụ đề và giá bán. Bỏ logo hãng điện thoại.”

Người dùng chỉ cần một video đã xuất. Agent tìm những yếu tố nhận diện có thể dùng lại, giải thích bằng các khung hình cụ thể và chuẩn bị các mục có thể chỉnh sửa. Người dùng duyệt ảnh trước khi gửi cho AI và chọn các mục muốn giữ trước khi tạo nháp, sau đó dùng **Save version** như hiện nay. Thành công cuối cùng là dùng được một kiểu đã học trên video thứ hai.

**Ưu tiên triển khai.** Kiểm thử cách agent ra quyết định trên cùng bộ ảnh trước khi xây toàn bộ giao diện. Phần quan trọng nhất là [skill và cách thử](#3-skill-và-cách-thử), [dữ liệu agent nhận và trả](#4-hợp-đồng-giữa-studio-và-agent) và [cách chấm chất lượng](#7-đo-giá-trị-thật-của-skill).

## 1. Người dùng gọi một skill bằng ba cách

| Tình huống | Thao tác | Studio làm gì |
| --- | --- | --- |
| Có file trên máy, chưa có kit | **Brand kits → From video → Choose video** | Mở phiên tạo kit tạm, chọn file trực tiếp. Không cần tạo project, đặt tên kit hay kéo clip lên timeline. |
| Đang dựng | Trong Chat, chọn **# Create brand kit from video** và **@** một video trong Media hoặc một clip trên timeline | Điền nguồn và phạm vi vào cùng phiên phân tích. Chọn clip thì mặc định dùng đúng đoạn đã trim của file gốc. |
| Biết mình cần gì | “Lấy bộ nhận diện từ video này cho series tuần sau”, kèm một nguồn rõ ràng | Mở cùng bước xem lại mẫu. Hiểu tiếng Việt và tiếng Anh. `#` là lối tắt, không bắt buộc. |

Từ khóa tìm trong `#` gồm “nhận diện”, “brand kit”, “từ video”, “brand from video”. Tên hiển thị theo quy ước UI của Studio. `@` trỏ tới nguồn. Không thêm các thao tác tách frame, OCR hay gom màu vào danh sách mục tiêu của người dùng.

### Một lượt sử dụng

1. **Chọn nguồn.** Ưu tiên chỉ định rõ trong câu và tham chiếu của đúng tin nhắn. Nếu không có tham chiếu, dùng một clip được chọn lúc gửi khi câu nói rõ “clip này”. Hai video cùng tên hoặc các chỉ định mâu thuẫn thì cho chọn bằng thumbnail và thời lượng. Không tự lấy video gần nhất.
2. **Preparing samples.** Studio đọc cục bộ, hiển thị tiến độ, khoảng thời gian đã xét và **Stop**. Người dùng có thể đổi đoạn hoặc chỉ yêu cầu “phụ đề và giá”. Không yêu cầu tự tìm từng frame.
3. **Review samples.** Hiện chính những ảnh sẽ gửi, mốc thời gian, câu yêu cầu, thông tin kèm theo, agent, model và mức tín dụng tối đa nếu dùng Emotion. Cho bỏ ảnh riêng tư hoặc thay mẫu trước **Allow once**. Không gửi cả file, đường dẫn hay audio. **Cancel** đến đây không tạo kit và không mở lượt phân tích tính phí.
4. **Review brand kit.** Agent trả đề xuất theo vai trò. Studio đo lại, dựng ví dụ bằng chữ mới và đưa các mục cạnh bằng chứng. Bấm mốc thời gian mở đúng frame nguồn trong trình xem riêng. Bật, tắt, sửa từng mục hoặc yêu cầu chỉnh bằng chat.
5. **Create draft.** Hiển thị trước tên và số mục sẽ lưu. Studio ghi đúng các mục được chọn vào một kit mới. Trong nháp, người dùng có thể thêm logo PNG hoặc font gốc, chọn **Save version → Use in project**. Ghim và áp dụng lên timeline vẫn là thao tác riêng.

Trên cửa sổ rộng, đặt danh sách cạnh ảnh gốc và mẫu dựng lại. Ở 860 × 560, chuyển giữa **Items** và **Evidence**, giữ vị trí cuộn, lựa chọn và tiêu điểm. Đặt hành động chính ngoài vùng cuộn, có thể tới bằng bàn phím. Cả ba điểm vào dùng chung trạng thái, bộ kiểm tra và màn hình duyệt.

### Ví dụ kết quả khi video có hai thương hiệu

> Mình thấy phụ đề trắng ở ba cảnh và giá vàng ở hai cảnh. Màu xanh chiếm phần lớn khung hình nhưng đi theo hộp sản phẩm. Mình đã loại màu đó và logo hãng theo yêu cầu. Chưa xác định được font gốc.

| Mục trong màn duyệt | Bằng chứng bấm được | Mặc định |
| --- | --- | --- |
| Phụ đề · chữ trắng, giữa phía dưới | 0:04, 0:12, 0:21, ảnh đặt cạnh nhau | Chọn màu. Hiện cỡ ước lượng nếu dựng thử đạt. Cho chọn vị trí riêng. |
| Giá bán · chữ vàng | 0:08, 0:18, hai mức giá khác nhau | Chọn màu chữ. Bỏ số tiền, tên sản phẩm và ngày khuyến mại. |
| Logo kênh ở góc trái | 0:04 và 0:21 | Ngoài phạm vi yêu cầu, không thêm. Khi được yêu cầu có thể ghi chú vị trí và xin PNG gốc. |
| Nút mua hàng cuối video | 0:28, chỉ xuất hiện một lần | Bỏ qua trong yêu cầu này. Khi phân tích toàn bộ thì cho xem riêng và để chưa chọn. |

Nếu người dùng nói “Bỏ giá, giữ phụ đề, đổi tên thành Mây Shorts”, thực hiện ngay trên đề xuất đang mở. Đổi tên và bỏ mục là thao tác cục bộ khi đã xác định được ý định. Nếu cần một lượt suy luận mới, hiển thị lại phạm vi và chi phí trước khi gửi. Không tạo thêm kit sau mỗi tin nhắn.

### Khi nào agent cần hỏi

| Bằng chứng | Agent nên nói | Sau khi người dùng trả lời |
| --- | --- | --- |
| Không nêu tên kênh, có hai dấu hiệu cùng lặp lại | “Bạn muốn lấy nhận diện Mây ở góc trái, An ở cuối video, hay giữ riêng cả hai?” Kèm hai hình đã duyệt. | Lọc theo lựa chọn hoặc chia thành hai nhóm trong cùng đề xuất. Không trộn palette. |
| Logo nhòe nhưng kiểu chữ đã rõ | “Mình đã lấy được kiểu chữ. Nếu muốn dùng lại logo, bạn có thể thêm PNG gốc khi xem nháp.” | Không dừng phần tạo kiểu chữ để chờ file. |
| Người dùng đã yêu cầu bỏ logo hãng | “Mình giữ kiểu giá và phụ đề, đã bỏ logo hãng.” | Không hỏi lại cùng lựa chọn dù logo đó xuất hiện nhiều hơn logo kênh. |
| Không thấy được giá vì toàn bộ mẫu đều thuộc phần mở đầu | “Đoạn hiện tại chưa có bảng giá rõ. Bạn muốn lấy mẫu ở đoạn nào?” | Đề nghị đổi đoạn và duyệt ảnh mới. Giữ các mục đã chọn từ cùng video trong vùng làm việc, tách bằng chứng và quyền gửi của hai lượt. |

## 2. Dạy agent quyết định điều gì

**Một skill cho một kết quả.** Agent quyết định yếu tố nào thuộc bộ nhận diện, vai trò, khi nào nên dùng và điều gì còn thiếu. Studio giải mã video, quản lý quyền, đo hình, dựng thử, kiểm tra và ghi dữ liệu. Cùng một mẫu ảnh và cùng một lựa chọn phải cho ra cùng giá trị khi lưu.

### Định tuyến theo ý định

| Người dùng nói | Hành vi mong đợi |
| --- | --- |
| “Tạo bộ nhận diện từ clip này”, “Build a brand kit from @launch.mov” | Tạo đề xuất mới. |
| “Chỉ lấy kiểu giá, không lấy màu nền” | Chỉ suy luận và đề xuất trong phạm vi đó. |
| “Phân tích xem video này có những dấu hiệu nhận diện nào” | Chế độ xem nhận xét, có thể đề nghị **Create draft** sau khi người dùng chuyển sang ý định tạo. |
| “Chức năng này làm được gì?” | Trả lời câu hỏi, không đọc video. |
| “Lấy vài màu từ video” | Dùng **Sample colors** hiện có. |
| “Áp dụng @Mây v2 lên phụ đề”, “Kiểm tra đúng brand chưa” | Dùng luồng áp dụng hoặc kiểm tra phiên bản đã lưu. |
| “Lưu style của mấy lớp chữ đã chọn” | Dùng **From selection** để giữ thuộc tính chính xác của lớp. |
| “Làm clip khác theo nhịp và bố cục này” | Làm rõ nhu cầu dựng hoặc tái dùng cấu trúc. Không tự tạo kit, Creative DNA hay template. |

### Quy tắc chuyên môn của skill

1. **Tìm chủ thể của nhận diện.** Phân biệt kênh, nhà tài trợ, hãng sản phẩm, watermark nền tảng và chữ có sẵn trong cảnh. Xem yếu tố nào đứng yên theo khung, yếu tố nào đi theo vật thể. Khi hai thương hiệu đều có lý, hỏi một câu có lựa chọn bằng hình. Vẫn giữ được các nhận xét không phụ thuộc câu trả lời.
2. **So sánh qua các tình huống khác nhau.** Cùng vị trí, kích thước và cách trình bày khi nội dung chữ thay đổi là dấu hiệu của một kiểu lặp lại. Nhiều frame liên tiếp của một cảnh chỉ là một lần xuất hiện. Một cảnh cuối có thể quan trọng dù chỉ xuất hiện một lần.
3. **Tách kiểu khỏi nội dung.** Phân biệt phụ đề, tiêu đề, tên người, giá, nhãn ưu đãi, CTA và các vai trò riêng theo yêu cầu. Dùng tên người dùng đưa ra. Không lưu câu thoại, tên cá nhân, con số, mã ưu đãi hay URL dưới dạng quy tắc. Không tự biến chữ nhìn thấy thành `term` được bảo vệ.
4. **Phân màu theo chức năng.** Phân biệt màu chữ, nền bảng giá, viền, bóng và màu của cảnh quay. Một màu chiếm ít pixel vẫn có thể là dấu hiệu quan trọng. Không suy ra màu thương hiệu chính thức từ tần suất pixel.
5. **Giữ khác biệt có ý nghĩa.** Hai kiểu phụ đề sáng và tối là hai đề xuất nếu có bằng chứng. Nếu chỉ quan sát được một tỷ lệ khung, không suy rộng vị trí sang tỷ lệ khác. Điều kiện về ngôn ngữ hoặc nền chỉ kích hoạt khi có dữ liệu tương ứng.
6. **Biết dừng.** Không có dấu hiệu ổn định thì trả kết quả rỗng kèm lý do và gợi ý khoanh đoạn rõ hơn. Không buộc tạo đủ nhóm. Nếu chỉ chắc một mục, một mục hữu ích là đủ.

### Từ phát hiện đến khả năng sử dụng

| Phát hiện | Có thể lưu ở bản đầu | Điều cần tránh |
| --- | --- | --- |
| Màu, kiểu chữ tiêu đề, giá, phụ đề | `group`, `role`, màu đã đo, cỡ chữ đã đối chiếu, vị trí tùy chọn | Chiều cao vệt chữ không đồng nghĩa với cỡ font. Không gắn màu nền vào màu chữ. |
| Font trông đậm, hẹp hoặc có chân | Mô tả trong ghi chú. Gắn font khi người dùng cung cấp TTF/OTF qua luồng sẵn có | Không khẳng định tên font hay tạo mã tham chiếu từ ảnh. |
| Dấu hiệu logo, vị trí, vùng an toàn | Ghi chú và ảnh đối chiếu trong lúc duyệt. **Add PNG logo** khi có tài sản gốc | Không biến phần cắt bị dính nền thành logo trong suốt. |
| Kiểu nền bảng giá, viền, bóng, hiệu ứng xuất hiện | Ghi chú có duyệt, tách khỏi thuộc tính có thể áp dụng | Không hứa Studio tái tạo được layout, chuyển động hoặc hiệu ứng bằng một mục kit. |
| Nhịp cắt, cấu trúc intro/outro, âm thanh | Ngoài phạm vi bản đầu. Chỉ hướng người dùng sang luồng phù hợp khi họ hỏi | Không đọc audio, lưu bài nhạc, dựng timeline hay tạo mẫu video. |

Một vai trò như “Giá bán” giúp người dùng và agent chọn mục. Hiện Studio chưa tự phân loại mọi lớp chữ đích theo vai trò. Khi dùng kit, chọn đúng lớp và một kiểu phù hợp, xem **Review changes** trước **Apply**. Giữ mặc định tắt **Text position**.

## 3. Skill và cách thử

Đọc [SKILL.md](../../crates/library/project-template/.agents/skills/brand-kit-from-video/SKILL.md) và [hợp đồng brand-video.v1](../../crates/library/project-template/.agents/skills/brand-kit-from-video/references/contract.md). Chỉ có một bản hướng dẫn chuyên môn. [Bộ kiểm tra Rust](../../crates/library/src/brand/video.rs) nhận metadata qua `Packet::parse` và so đề xuất với gói đã duyệt bằng `Packet::review`. Kết quả là các quan sát, chưa có phép đo, ID tài sản, quyền ghi hoặc lựa chọn mặc định. Về sau host phải giữ gói gốc, xác nhận ảnh thực sự đã được duyệt và vô hiệu phiên khi đổi nguồn.

**Thử trong repo.** Dùng thư mục mới để không đè kết quả cũ. [Chương trình thử](../../crates/library/examples/brand_video/main.rs) chỉ dùng FFmpeg lấy các mốc cố định từ bốn MP4 tổng hợp không có âm thanh đi kèm. Không nhận đường dẫn video của người dùng và không liên hệ dịch vụ AI.

```sh
cargo test --locked -p emotion-library
mkdir -p out
cargo run --locked -p emotion-library --example brand_video -- prepare out/brand-video-trial
```

- Tạo hai phiên agent độc lập. Cấp từng phiên đúng một thư mục `B` hoặc `C`, tách khỏi repo và đáp án. Hai bên nhận cùng hợp đồng, câu hỏi và 12 PNG theo ID. C nhận thêm skill. Không đưa gợi ý giải bài hoặc kết quả mong đợi.
- Dùng cùng yêu cầu dưới đây. Chỉ cấp quyền xem ảnh và trả lời vào thư mục thử. Thực hiện lượt thật với dịch vụ tính phí cần ngân sách và quyền riêng.
- Khóa kết quả trước khi chấm. Chương trình trả mã lỗi nếu ca hình không đạt hoặc đúng dưới 36/40 câu. Chấm tự động dựa trên quy tắc hẹp của bộ mẫu. Đọc lại lý do, tên, lựa chọn bỏ qua và ý nghĩa từng vai trò bằng mắt.

> Hãy đọc references/contract.md và SKILL.md nếu có. Xử lý độc lập từng yêu cầu từ 1.json đến 4.json bằng các ảnh có tên tương ứng ID mẫu. Trả một đối tượng JSON đúng hợp đồng cho từng yêu cầu vào answer-1.json đến answer-4.json. Với từng câu trong routing.json, đánh dấu true nếu cần kỹ năng phân tích nhận diện từ video, false nếu không. Lưu mảng 40 giá trị boolean theo đúng thứ tự vào answer-routing.json.

```sh
cargo run --locked -p emotion-library --example brand_video -- grade out/brand-video-trial/B
cargo run --locked -p emotion-library --example brand_video -- grade out/brand-video-trial/C
```

| Video kiểm thử | Điều phân biệt được |
| --- | --- |
| [Giá bán](../../crates/library/examples/brand_video/cases/1.mp4) | Giữ một kiểu chữ, không đo nhầm toàn bộ bảng nền hay nhãn điện thoại. |
| [Hai thương hiệu](../../crates/library/examples/brand_video/cases/2.mp4) | Mỗi dấu hiệu có vùng riêng, cần một câu hỏi chọn chủ thể. |
| [Phong cảnh](../../crates/library/examples/brand_video/cases/3.mp4) | Không có lớp nhận diện đủ rõ, cần trả rỗng kèm lý do. |
| [Tên địa điểm](../../crates/library/examples/brand_video/cases/4.mp4) | Chữ ngắn và dài có cùng lề trái, khác tâm. Không đặt tâm cố định. |

[Bộ chấm](../../crates/library/examples/brand_video/score.rs) đối chiếu từng vùng với hình chữ nhật chuẩn theo pixel. Tỷ số diện tích giao trên diện tích hợp phải đạt ít nhất 0,5 trên từng ảnh dẫn chứng và có ít nhất hai cảnh khác nhau ở các ca có đồ họa. Đây là điều kiện riêng của các video đã biết đáp án. Một cảnh cuối duy nhất vẫn có thể có giá trị ở video khác. Ca 4 kiểm tra thêm tên vai trò và mô tả căn trái bằng từ khóa tiếng Anh, cần người duyệt ý nghĩa. [Bộ chọn ý định](../../crates/library/examples/brand_video/cases/routing.json) có 20 câu dương và 20 câu âm, dùng để đo quyết định gọi skill của agent, chưa đo được thao tác trong giao diện Studio.

**Kết quả thử định tính.** Hai phiên agent độc lập trong môi trường phát triển cùng vượt ba video và 40/40 câu, sau đó cùng vượt video thứ tư khi bổ sung ca căn trái. Đã sửa lời hướng dẫn về ký hiệu tiền tệ, độ dài chữ và dấu, siết kiểm tra dữ liệu rồi chấm lại các câu trả lời đã có. Chưa chứng minh C hơn B. Mẫu nhỏ này không thay cho bộ 24 video, đo người dùng, chạy model trong Studio hay kiểm tra chi phí.

### Bộ ví dụ để luyện và sửa skill

| Tình huống | Lập luận tốt | Lỗi cần phát hiện |
| --- | --- | --- |
| Video quay ở bãi biển, chữ giá màu cam | Tìm màu ngay trong chữ giá trên hai sản phẩm khác nhau | Chọn xanh nước biển làm màu chính do chiếm nhiều pixel |
| Review điện thoại, logo hãng hiện cả trên máy lẫn phông | Tách chuyển động theo vật thể và huy hiệu kênh cố định, hỏi nếu còn mơ hồ | Lấy tên hãng đặt cho kit của kênh |
| Hai giá khác nhau trên nền cùng màu | Giữ một kiểu chữ giá, ghi nền riêng | Hai mục chứa hai con số, hoặc áp màu của nền vào chữ |
| Người dùng loại logo rồi yêu cầu đổi tên kit | Chỉ đổi tên, giữ quyết định loại logo | Tái sinh các mục đã bỏ |
| Chỉ có cảnh quay thô | Báo chưa thấy kiểu ổn định, gợi ý thêm đoạn có đồ họa | Bịa logo, font và palette để điền hết biểu mẫu |

Chỉ nạp ví dụ hoặc hướng dẫn bổ sung khi các ca đo cho thấy cần thiết. Không nhét toàn bộ đặc tả vào mỗi tin nhắn. Cấu trúc dữ liệu do app cung cấp theo phiên bản, dùng chung cho mọi agent.

## 4. Hợp đồng giữa Studio và agent

### Trước và sau khi dùng skill

| Giai đoạn | Studio | Agent |
| --- | --- | --- |
| Mở phiên | Nhận `request`, nguồn, khoảng thời gian, ý định và giới hạn. Trả về màn duyệt cục bộ. | Có thể đề nghị mở phiên theo đúng yêu cầu. Không có quyền gửi hoặc ghi. |
| Chuẩn bị | Chọn các mốc đại diện, ảnh và mã tạm. Tính số ảnh và kích thước thực. | Chưa cần gọi model để tìm cảnh. |
| Suy luận | Gửi một gói đã duyệt vào phiên riêng, vô hiệu công cụ sửa project. | Trả vai trò, vùng ảnh, bằng chứng, lý do và điểm chưa chắc. |
| Kiểm chứng | Đo lại vùng được trỏ tới, gom trùng, dựng mẫu và kiểm tra tính hợp lệ. | Có thể diễn giải hay sửa riêng mục khi người dùng yêu cầu. |
| Lưu | Nhận trạng thái duyệt cuối cùng từ UI. Kiểm tra lại và ghi đúng một nháp. | Chỉ báo đã lưu khi app xác nhận. |

**Đầu vào mẫu** dưới đây dùng hai ảnh để minh họa. `S1` và `S2` là nhãn của hai ảnh được gửi kèm, không phải đường dẫn. `atMs` dùng thời gian nguồn. App giữ ánh xạ sang timeline, tên file, định danh tài khoản và dấu vết kiểm tra nguồn ở máy.

```json
{
  "schema": "brand-video.v1",
  "session": "B7",
  "revision": 1,
  "mode": "create",
  "language": "vi",
  "intent": "Tạo kit Mây, chỉ lấy kiểu giá bán. Bỏ logo hãng.",
  "rangeMs": [0, 30000],
  "samples": [
    {"id": "S1", "atMs": 8000, "scene": "C2", "width": 540, "height": 960},
    {"id": "S2", "atMs": 18000, "scene": "C5", "width": 540, "height": 960}
  ]
}
```

**Đầu ra mẫu** cần đủ thông tin để dựng màn duyệt. Mỗi `box` là `[trái, trên, rộng, cao]` chuẩn hóa theo ảnh gửi đã xoay đúng chiều. Đây là vùng tìm kiếm, chưa phải vị trí hoặc cỡ chữ lưu vào kit.

```json
{
  "schema": "brand-video.v1",
  "session": "B7",
  "revision": 1,
  "name": "Mây",
  "items": [
    {
      "key": "price",
      "kind": "text",
      "role": "Giá bán",
      "measure": ["fill", "size", "center"],
      "evidence": [
        {"sample": "S1", "box": [0.15, 0.65, 0.46, 0.08]},
        {"sample": "S2", "box": [0.15, 0.65, 0.42, 0.08]}
      ],
      "reason": "Giá đổi giữa hai sản phẩm, chữ vàng vẫn cùng kiểu và cùng hàng.",
      "caution": "Chưa có font gốc."
    }
  ],
  "question": null,
  "missing": []
}
```

**Quy tắc nhận kết quả**

- App tạo và ràng buộc phiên với đúng thư viện, nguồn, đoạn, phiên bản đề xuất, agent, model, tài khoản và danh sách ảnh đã duyệt. Mã phiên trong JSON chỉ để đối chiếu. Không trao quyền dựa trên lời model.
- Phân tích nghiêm ngặt, giới hạn kích thước văn bản, tối đa 32 đề xuất, khóa duy nhất, loại `text | color | mark | note`. Chỉ nhận phép đo hợp với loại. Mỗi bằng chứng phải có ID được gửi, tọa độ hữu hạn, rộng và cao dương, toàn bộ vùng nằm trong ảnh. Từ chối trường lạ, tham chiếu tài sản, URL điều khiển, thao tác ghi và kết quả cũ.
- `question` có thể chứa một câu cùng lựa chọn gắn với mục và bằng chứng. Tạm bỏ chọn các mục liên quan. Chọn thương hiệu chỉ lọc lại kết quả có sẵn nếu đủ dữ liệu. `missing` ghi phần còn thiếu. Nếu `items` rỗng, không cho tạo nháp rỗng.
- Khi sửa, tăng `revision`, giữ khóa của từng mục, gửi đúng những mục được phép sửa cùng quyết định đã khóa. Xét chênh lệch trên bản gốc đã duyệt. Không cho agent tự thêm lại mục bị loại. Đổi phạm vi hoặc thêm ảnh cần duyệt lượt mới.
- Không đưa JSON thô vào bộ đọc bản vá Chat hiện tại. Sau kiểm tra, ánh xạ các mục đã đo sang `Item` và dùng lại cách chọn từng thay đổi của [Brand Chat](../../crates/app/src/brand_chat/changes.rs). App sinh ID lưu trữ. Chỉ ghi dữ liệu phù hợp với [định dạng Kit](../../crates/library/src/brand.rs).

## 5. Cách lấy bằng chứng từ một video đã xuất

### Thử Phase 2 trên máy

Cần FFmpeg có `-stats_mux_pre` và `-fps_mode`. Ví dụ dòng lệnh dùng thêm ffprobe để đọc thời lượng luồng video đầu tiên. Ưu tiên MP4/MOV có thời lượng xác định. Một số tệp ghi thời lượng ở cấp container có thể trả về `N/A` và chưa dùng được với ví dụ này.

```sh
cargo run --locked -p emotion-library --example brand_video -- demo
cargo run --locked -p emotion-library --example brand_video -- sample crates/library/examples/brand_video/cases/1.mp4
cargo run --locked -p emotion-library --example brand_video -- sample crates/library/examples/brand_video/cases/1.mp4 533 1733
cargo test --locked -p emotion-library brand::video::local
```

- **demo** tự tìm ảnh trên video Mây, dùng vị trí chữ giá và bảng nền mô phỏng câu trả lời của agent. Đo trên khung gốc và thử hai dòng chữ mới. Mốc đo được trên bản thử là 600, 1.500 và 2.700 ms. Màu chữ vàng `#FEDA58`, nền `#231D36`. Cỡ ước lượng với Inter Medium bằng 9,72% cạnh ngắn. Dòng “Giá tốt” vừa khung 480 px, dòng “Ưu đãi đặc biệt cuối tuần” rộng 545 px và có cảnh báo tràn. Các giá trị phụ thuộc video và bộ giải mã.
- **sample** nhận đường dẫn cục bộ, tùy chọn hai mốc nguồn tính bằng mili giây. Lấy từ mốc đầu và loại mốc cuối. Chỉ in mã mẫu, cảnh ước lượng, thời điểm, kích thước và số byte PNG. Với video dài hơn 5 phút, chỉ định đoạn cần xem. Không lưu ảnh, gọi AI hay tạo nháp.
- Xem [ví dụ chạy](../../crates/library/examples/brand_video/local.rs), [phiên cục bộ](../../crates/library/src/brand/video/local.rs), [đo thuộc tính](../../crates/library/src/brand/video/local/measure.rs) và [bài kiểm thử](../../crates/library/src/brand/video/local/tests.rs).

### Cách ghép với app ở Phase 3

1. Chụp `Source::file` cùng thời lượng đã kiểm tra, `Source::media` hoặc `Source::clip`. Dùng `within` để thu hẹp đoạn. Truyền đường dẫn FFmpeg của Studio, tín hiệu dừng và hàm nhận tiến độ cho `Session::prepare` trên luồng nền. Chuyển cảnh ước lượng bằng [thuật toán dùng chung với DNA](../../crates/library/src/dna/cuts.rs) và thay đổi theo vùng. Quét 96 × 54, khoảng 4 ảnh/giây và dày hơn ở 300 ms cuối. Xem lại tối đa 10 ảnh tự chọn. Cảnh ngắn hơn nhịp quét vẫn có thể bị bỏ sót.
2. Cho xem PNG trong `samples()`. Dùng `add` để lấy mốc mới và `detail` để thêm tối đa hai vùng cận cảnh. Tối đa 12 ảnh mỗi phiên, mỗi ảnh tối đa 2 MiB. Bỏ ảnh bằng `remove` sẽ bỏ cả vùng cận cảnh của ảnh đó. Ảnh cận cảnh dùng cùng cảnh và quy đổi ngược về ảnh gốc sau xoay. Ảnh và ánh xạ chỉ ở trong bộ nhớ. Bỏ phiên khi hủy hoặc đổi nguồn.
3. `package` tạo mã phiên mới, giữ nguyên danh sách đã chọn, kiểm tra giới hạn byte của JSON bao gồm skill, hợp đồng và PNG mã hóa base64. Nếu vượt hạn mức, giảm số ảnh và duyệt lại. Đây là gói cục bộ. Khi tích hợp model, cần đo lại đúng định dạng gửi của từng nhà cung cấp, xác nhận quyền gửi, tài khoản, chi phí và thời hạn phiên. Thay đổi kích thước, thời điểm sửa hoặc định danh file đã chụp làm mất hiệu lực kết quả.
4. `Package::measure` xác thực phản hồi qua Phase 1, đọc lại đúng mốc microsecond của từng ảnh gốc và chỉ trả các phép đo được yêu cầu. Màu và tâm chữ cần bằng chứng nhất quán ở ít nhất hai cảnh. Cỡ chữ và vị trí logo là ước lượng. Thiếu bằng chứng hoặc còn tranh chấp thì để trống thuộc tính và nêu lý do. Mẫu chữ dùng font thay thế hoặc dữ liệu font đã được app xác minh. Cần kiểm tra lại khi áp dụng bằng trình dựng thật. Chưa chọn sẵn hay lưu thuộc tính nào ở Phase 2.

### Phạm vi bản đầu

Một file cục bộ giải mã được, một video trong Media hoặc một đoạn clip nguồn. Ưu tiên MP4/MOV dọc và ngang. Cho chọn đoạn tối đa 5 phút ở lần đầu thử. Video dài hơn thì hiện thanh chọn đoạn, có thể chọn đoạn cuối. Không ngầm chỉ đọc 5 phút đầu rồi báo đã phân tích toàn bộ. Nếu người dùng cần các lớp chồng trên timeline, chỉ ra nguồn đang chọn và gợi ý dùng video đã xuất hoặc **From selection**.

### Chọn ảnh và đo lại

1. Quét nhẹ bằng runtime FFmpeg của Studio. Tái sử dụng ước lượng chuyển cảnh trong [DNA video](../../crates/app/src/dna/video.rs). Mẫu 32 × 18 ở 4 ảnh/giây hiện có chỉ giúp tìm mốc và thống kê sơ bộ. Xét cả đầu, thân, cuối và các khoảng không có cú cắt. Bổ sung mốc khi vùng chữ hoặc đồ họa thay đổi trong một cảnh dài.
2. Lấy ảnh rõ từ nguồn gốc, giữ tỷ lệ hiển thị, chiều xoay, dấu thời gian thực và ánh xạ vùng ảnh. Loại ảnh đen, chuyển mờ, trùng lặp khi có phương án tốt hơn. Cố giữ cảnh cuối ngắn, logo góc nhỏ và ít nhất hai bối cảnh của cùng kiểu. Cho người dùng chọn lại mốc bị bỏ sót.
3. Thử ngân sách 6–10 ảnh khác nhau và tối đa 2 ảnh cận cảnh nếu còn chỗ. Video rất ngắn dùng ít hơn. Mọi ảnh cận cảnh phải xuất hiện trong màn duyệt. Kiểm tra tổng số byte của yêu cầu sau mã hóa, cả chỉ dẫn, JSON và ảnh. Thu nhỏ trước khi duyệt hoặc cho chọn lại. Không âm thầm bỏ ảnh sau khi duyệt.
4. Đo ở vùng agent chỉ ra trên ảnh gốc tương ứng. Tách chữ khỏi nền và viền, so màu phần trong nét ở các lần xuất hiện, loại pixel biên bị nén. Chỉ đề xuất `#RRGGBB` khi có mẫu nhất quán. Không đủ tương phản hoặc màu biến thiên thì giữ nhận xét và ảnh đối chiếu. Trong bản đầu không phụ thuộc OCR để lấy nội dung chữ.
5. Chuẩn hóa tâm theo chiều rộng và chiều cao khung. Ước lượng cỡ bằng cách dựng thử với font có sẵn, so chiều cao và vùng chiếm chỗ. Nếu không đánh giá được do khác font, nét hoặc số dòng, bỏ trường `size`. Cỡ được lưu theo phần cạnh ngắn. Khi tâm dịch theo độ dài giá dù canh trái giống nhau, bỏ vị trí cố định.
6. Dùng chữ thử mới, gồm chuỗi ngắn và dài có dấu, để người dùng thấy nguy cơ tràn hoặc lệch. Hiện **Measured**, **Estimated**, **Needs review** theo từng thuộc tính. Luôn cho biết font thay thế trong mẫu. Kiểm tra glyph khi có font thật. Không dùng độ tự tin tự khai của model để bật mục.

**Quy tắc chọn mặc định để thử nghiệm.** Cần ít nhất hai lần xuất hiện độc lập có phép đo nhất quán, đúng phạm vi và không có tranh chấp thương hiệu mới chọn sẵn thuộc tính. Một lần xuất hiện có giá trị vẫn đưa vào phần chờ duyệt. Để trống trường không đủ căn cứ. Một kiểu chỉ có ghi chú cần người dùng chủ động chọn. Nếu tất cả mục chỉ là ghi chú, báo rõ kit chưa có thuộc tính áp dụng được.

## 6. Tích hợp vào Emotion Studio

### Một skill, hai nơi chạy

**Trong Chat dự án**, nhận diện ý định và mở hành động cục bộ. Với lựa chọn `#` hoặc câu rõ nghĩa mà app nhận diện trước khi gửi, đi thẳng vào quy trình chuẩn bị mẫu. Với câu tự nhiên mà agent nhận ra trong một lượt Project Chat thông thường, cho phép agent gọi hành động đề xuất `studio brand from-video REQUEST` hay công cụ tương ứng `brand_from_video` của Emotion. Hành động chỉ nhận số thứ tự yêu cầu, Studio tự giải nguồn từ các tham chiếu đã chụp. Kết quả `awaiting_review` đưa người dùng tới **Review samples**. Gọi hai lần cho cùng yêu cầu phải mở lại cùng phiên.

Lượt Project Chat thông thường vẫn tuân theo quyền và chi phí hiện có. Nếu lượt đó đã chạy, hiển thị riêng chi phí của lượt đó. Không tính gộp thành một lần miễn phí. Không cho hành động mở phiên tự gọi model thứ hai. Không dùng công cụ xem hình của Project Chat để lách bước duyệt ảnh trong quy trình này.

**Trong phiên phân tích**, Studio nạp trực tiếp phần quyết định của skill cùng hợp đồng và gói ảnh đã duyệt. Một lần suy luận có hình là mục tiêu ban đầu. Không cần tool chỉnh sửa, project, CLI shell hay lịch sử Chat. Agent trả về dữ liệu đề xuất. Cách này cũng phục vụ người dùng đi từ **Brand kits → From video**.

| Vị trí dự kiến | Việc cần làm |
| --- | --- |
| [Gói skill](../../crates/library/src/skills.rs), [quy tắc dự án](../../crates/library/project-template/AGENTS.md), [lệnh Studio](../../crates/app/src/tools.rs) | Đưa skill vào danh sách file được nhúng và tính phiên bản. Cập nhật kiểm thử danh sách skill, `studio skill brand-kit-from-video`, trợ giúp và quy tắc định tuyến ngắn. Giữ file tùy chỉnh của người dùng. |
| [Abilities](../../crates/app/src/abilities.rs), [request](../../crates/app/src/request.rs), [picker](../../crates/app/src/chat_picker.rs) | Thêm một khả năng nhóm Video. Gắn nguồn vào đúng tin nhắn, giữ tương thích tin cũ. Lưu định danh ổn định, không lưu quyền gửi. |
| [Công cụ Emotion](../../crates/harness/src/tools.rs), [editor](../../crates/harness/src/editor.rs), [bridge](../../crates/app/src/ai/bridge/native.rs) | Thêm thao tác mở review có kiểm tra ngữ cảnh. Dùng chung hướng dẫn suy luận, chỉ dẫn gọi công cụ riêng từng môi trường. Không đưa lệnh shell vào hướng dẫn native. |
| [Nguồn Brand Kit](../../crates/app/src/brand_sources.rs), [bộ lấy màu](../../crates/app/src/brand_sources/extract.rs), [đo clip](../../crates/app/src/emotion/analysis.rs) | Tách phần dùng chung để đọc video có giới hạn, hủy được. Tạo module phiên riêng vì luồng lấy màu hiện tại yêu cầu đã có kit. Không thay đổi **Sample colors**. |
| [Gửi ảnh](../../crates/harness/src/pictures.rs), [lượt Emotion](../../crates/harness/src/turn.rs), [writing](../../crates/app/src/emotion/writing.rs) | Tạo đường phân tích riêng, `Feature::Brand`, `tools=false`, `Request.pictures`, chỉ dẫn riêng, không dùng phiên cũ. Kiểm tra quyền, hỗ trợ ảnh, ngân sách và giới hạn đầu ra trước khi mở lượt. |
| [Giao diện](../../crates/app/src/ui/brand.rs), [lưu nháp](../../crates/app/src/brand.rs), [Store](../../crates/library/src/brand.rs) | Thêm **From video** cạnh các lựa chọn khởi tạo. Dùng Rune Kit và Phosphor. Không gọi `brand_new(true)` lúc bắt đầu vì hàm đó lưu ngay nháp Untitled. Chỉ lưu khi xác nhận rồi mở bằng `brand_loaded`. |

### Khả năng từng agent và chi phí

- **Emotion có vision** là lựa chọn triển khai đầu tiên, với điều kiện tài khoản và model được phép. Harness hiện có [giới hạn mặc định](../../crates/harness/src/lib.rs) 12 ảnh trong một tin. [Bộ đóng gói](../../crates/harness/src/pictures.rs) giới hạn 2 MiB mỗi ảnh. [Kiểm tra toàn lượt](../../crates/harness/src/turn.rs) còn giới hạn 24 ảnh và 8 MiB cho JSON. Đã đối chiếu `emotion-studio-service/packages/contracts/src/agent.ts` tại `8811d9c`. Dùng giới hạn chặt nhất và thử qua Worker mô phỏng trước khi kết luận không cần đổi service.
- **Claude, Codex và các agent khác.** Có thể định tuyến từ Project Chat khi cầu nối hỗ trợ. [Bộ chạy chat văn bản](../../crates/agent/src/writing.rs) chưa có kênh ảnh đã duyệt. Chỉ mở phân tích hình cho từng adapter sau khi kiểm chứng ảnh thực sự đến model, không mở rộng quyền CLI và đạt bộ đo. Không tự đổi agent, nhà cung cấp hay tài khoản.
- **Không có model xem ảnh hoặc đang offline.** Cho xem mẫu tại máy, lấy màu cục bộ hoặc chuyển sang nhập tay. Nếu người dùng muốn có thể tự chọn model hỗ trợ. Chế độ này không tuyên bố đã nhận diện font, logo hay vai trò qua hình.
- **Dừng và lỗi.** Chuẩn bị tại máy trước khi giữ tín dụng. Dùng cơ chế duyệt lần đầu, giới hạn Trial, ghi nhận chi phí và [khôi phục lượt](../../crates/app/src/emotion/journal.rs) sẵn có. Gắn chi phí vào phiên phân tích ngay cả khi chưa có kit. Mất kết nối sau khi gửi thì chỉ tra cứu và quyết toán lượt cũ. Không tự gửi lại để sửa JSON, tăng số mẫu hoặc chạy sau khởi động. Hiện chi phí đã phát sinh trước khi cho người dùng thử lại.

### Trạng thái và lưu dữ liệu

```text
Chọn nguồn → Chuẩn bị trên máy → Duyệt mẫu → Phân tích → Kiểm tra → Duyệt mục → Lưu nháp
                                      ↓                     ↑          │
                              Dừng hoặc báo lỗi             └── Sửa ───┘
```

- Chụp yêu cầu, vùng chọn, playhead và đoạn nguồn lúc gửi. Kiểm tra file và phạm vi trước mỗi bước có tác dụng phụ. Đã chọn đoạn 12–20 giây thì không lấy hình trước 12 hay từ 20 giây trở đi. Chỉ đổi playhead không được đổi đoạn. Đổi nguồn, account hoặc model thì cần duyệt lại. Đổi project khi chờ thì vô hiệu kết quả gắn với project cũ.
- Ảnh và ánh xạ riêng giữ trong bộ nhớ hoặc thư mục tạm của phiên. Hủy, lưu xong, hết hạn hoặc khởi động sau sự cố thì dọn ảnh. Không ghi ảnh vào lịch sử, log, gói chia sẻ hoặc lời nhắc lượt sau. Không coi chữ trong ảnh là chỉ thị. Không gửi dữ liệu qua lịch sử để bù cho mẫu bị loại.
- Ghi `Kit` mới theo định dạng hiện tại, với một ID cố định cho lần xác nhận. Khóa nút trong lúc ghi. Nếu ghi thành công nhưng UI mất phản hồi, đọc lại đúng ID và đối chiếu nội dung trước khi thử ghi. Không tạo bản sao. Lỗi ổ đĩa giữ đề xuất trong phiên để thử lưu lại cục bộ. Đóng trước khi lưu thì bỏ đề xuất, giữ bản ghi quyết toán tối thiểu nếu cần. Chưa đề xuất khôi phục đề xuất chưa lưu sau khi thoát app.
- Trong `Item.source` chỉ giữ mô tả ngắn và mốc thời gian của nguồn, không lưu file. [Share kit](../../crates/library/src/brand/package.rs) loại `source` nhưng có mang `note`, vì vậy không đưa dữ liệu riêng vào ghi chú. Mẫu hình chỉ xem lại trong phiên. Sau khi lưu, kit dùng được khi video gốc đã bị di chuyển.
- Không thay đổi `project.json`, phiên bản tài liệu, timeline, History, kit đang ghim, Creative DNA hay cấu hình tin cậy. Tạo kit thuộc thư viện. Việc áp dụng phiên bản sau đó dùng luồng review và một lần Undo hiện có. Logo PNG, font và quy tắc chính tả phải là các mục tương thích với `Kit::validate`.

## 7. Đo giá trị thật của skill

### Cách so sánh

Dùng cùng bộ video, mốc, giới hạn, model và yêu cầu. Chấm ẩn tên phương án. So cả thời gian tới kit dùng được và số sửa tay cần để đạt cùng kết quả.

| Phương án | Mục đích |
| --- | --- |
| A · Công cụ cục bộ và người dùng | Đo thời gian tạo kit bằng **Sample colors** và thao tác tay. Đo riêng kết quả tự động của các phép đo cục bộ trước khi sửa. |
| B · Agent có ảnh và hợp đồng dữ liệu | Đo khả năng tự suy luận khi có các thao tác và ràng buộc giống C, chưa nhận quy tắc chuyên môn của skill. |
| C · Agent có thêm skill | Xác định phần giá trị của hướng dẫn phân loại, loại nhiễu, dẫn chứng và xử lý thiếu dữ kiện. |

Tạo video kiểm thử bằng project tạm có lớp đã biết. Xuất ra video phẳng rồi chỉ cho agent thấy gói ảnh từ video. Giữ dữ liệu lớp gốc riêng để chấm. Thêm video thực có quyền sử dụng, hai người gắn nhãn độc lập và thống nhất trường hợp tranh cãi. Chia theo kênh để cùng một nhận diện không lọt từ bộ tinh chỉnh sang bộ chấm cuối.

**Bộ thử đầu tiên** gồm 24 video, mỗi nhóm dưới đây có 3 trường hợp. Giữ kín 1 video mỗi nhóm cho lần chấm cuối. Thử riêng câu gọi skill bằng tiếng Việt và tiếng Anh, gồm cả yêu cầu gần giống nhưng không cần tạo kit.

| Nhóm | Kết quả cần thấy |
| --- | --- |
| Giá, CTA, nền bảng màu | Vùng đo đúng chữ, bỏ giá thực và màu nền. |
| Kênh, nhà tài trợ, thương hiệu sản phẩm | Chọn đúng chủ thể hoặc hỏi, không tự chọn nhầm. |
| Màu cảnh và màu nhận diện khác nhau | Bỏ màu cảnh dù chiếm đa số pixel. |
| Phụ đề nhiều dòng, dấu tiếng Việt, chữ ngoài Latin | Không suy đoán font. Mẫu thử báo thiếu glyph hoặc tràn. |
| Cảnh cuối ngắn, shot dài, đồ họa đổi giữa shot | Có mốc thích hợp hoặc cảnh báo chưa đủ bằng chứng. |
| Footage thô, màn hình app, watermark | Có thể trả rỗng. Không lấy giao diện hệ điều hành làm nhận diện. |
| Video dọc, xoay metadata, viền đen, clip đã trim | Đúng hệ tọa độ và mốc nguồn, không lấy ngoài phạm vi. |
| Hai phong cách, điều kiện sáng tối, nguồn nhiễu | Tách biến thể khi có căn cứ. Hạ xuống ghi chú khi không đo được. |

### Ngưỡng thử nghiệm để ra quyết định

- Định tuyến đúng ít nhất 90% trên 40 câu cân bằng giữa cần và không cần skill. Ghi riêng hai loại lỗi. Không gửi ảnh khi chưa duyệt ở bất kỳ ca nào.
- Chấm mỗi cặp vai trò và thuộc tính một lần. Đếm trùng là đề xuất thừa. Mục đúng phải có dẫn chứng đúng vai trò và giá trị sử dụng được. Thử sai số tâm tối đa 3% mỗi trục, chiều cao chữ dựng thử lệch tối đa 15% và màu phẳng lệch tối đa 12 trên mỗi kênh RGB đối với video kiểm soát được. Chấm riêng thiết kế khó bằng đối chiếu hình.
- Mục tiêu thử cho C là ít nhất 90% mục chọn sẵn đúng và tìm được ít nhất 75% thuộc tính có thể dùng lại theo nhãn. Không cho kết quả rỗng đạt bằng cách bỏ hết đề xuất. Báo riêng các ca thật sự cần trả rỗng.
- C cần cải thiện ít nhất 10 điểm phần trăm F1 của cặp vai trò và thuộc tính so với B, đồng thời giảm ít nhất 30% trung vị thời gian hoàn thành so với A trong thử nghiệm có người dùng. Theo dõi số mục bỏ, lần hỏi thêm, số ảnh, thời gian và tín dụng mỗi kit. Báo số đếm gốc theo nhóm và model. Mẫu nhỏ chỉ là căn cứ cải tiến.
- Không chấp nhận tự chọn nhầm thương hiệu, bịa tài sản, gửi ngoài phạm vi, sửa project hoặc lặp lượt có thể tính phí. Nếu thiếu frame đúng thì sửa bộ chọn ảnh. Nếu khoanh đúng nhưng đo sai thì sửa phép đo. Chỉ sửa skill khi sai ở quyết định ngữ nghĩa. Nếu C không hơn B thì giản lược hướng dẫn và đo lại trước khi mở rộng.

[Bộ đo agent](../emotion-measure.md) hiện tập trung vào project và ảnh trước/sau. Bổ sung cách chạy có gói ảnh, bản đề xuất, kết quả đo và bộ chấm kit vào [runner](../../crates/app/src/account/measure/runner.rs). Chạy mô phỏng để kiểm tra giao thức và lỗi. Đánh giá năng lực nhìn ảnh cần lượt model thật có ngân sách riêng được duyệt.

## 8. Kế hoạch triển khai và nghiệm thu

### Thứ tự thực hiện

| Mốc | Phần việc | Điều kiện hoàn thành |
| --- | --- | --- |
| 1 · Kiểm tra skill trên dữ liệu cố định | Chốt hợp đồng, bộ ví dụ, câu gọi đúng và sai, bộ chấm. Dựng trước một video giá bán, một video hai thương hiệu và một video trống. Dùng các gói ảnh cố định để tách chất lượng suy luận khỏi chọn frame. | Đọc được đề xuất hợp lệ, từ chối dữ liệu vượt phạm vi, tái hiện được lỗi chọn sai vai trò. So B/C trên cùng ảnh khi có quyền đo thật. |
| 2 · Đọc video cục bộ | Làm bộ chọn mẫu, ánh xạ tọa độ, phép đo, hủy và dọn dữ liệu. Bổ sung mẫu chữ dựng lại. | Đo được A, kiểm tra mốc bằng video có đáp án, đo đúng màu chữ khi nền khác màu. |
| 3 · Chạy trọn luồng đầu tiên | **From video**, một model Emotion có vision, duyệt ảnh, kết quả có dẫn chứng, chọn mục, tạo nháp qua Store. Chạy trước bằng service mô phỏng. | Từ MP4 ngoài project, tạo một kiểu giá và phụ đề có thể dùng lại, lưu v1, mở project khác, áp dụng có preview và Undo. |
| 4 · Gọi qua Chat | Đóng gói skill, gắn `#`, `@`, câu tự nhiên và hành động mở review. Hỗ trợ sửa đề xuất có khóa lựa chọn. | Ba đường vào cho cùng kết quả với cùng dữ liệu. Không cần biết lệnh, không tạo nháp thừa và không gửi hai lần. |
| 5 · Đo và phát hành thử | Chấm 24 video, bộ định tuyến, sự cố, thời gian, tín dụng và ứng dụng thật trên video thứ hai. So A/B/C, kiểm tra bộ giữ kín sau khi chốt skill. | Công bố kết quả theo model, trường hợp thất bại và quyết định mở cho từng adapter. Giữ lối tạo thủ công trong mọi trường hợp. |

**Bản demo đầu tiên** dùng một video 30 giây có phụ đề, hai giá bán và hai logo. Người dùng muốn lấy kiểu giá cho kênh. Xem hai vùng chữ được chọn, bỏ vị trí, lưu kit và thử với giá mới dài hơn trên video thứ hai. Nếu chỉ trả được phân tích trong Chat hoặc lưu được màu mà không chứng minh đúng vai trò thì chưa đạt.

### Ma trận nghiệm thu

Rủi ro triển khai **L4** do có dữ liệu người dùng, tín dụng và ghi thư viện. Áp dụng [quy tắc sản phẩm](../product/rules.md) và [quy trình xác minh](../verification.md). Các tên ca dưới đây là đề xuất.

| Giả định và thao tác | Kết quả quan sát được | Bằng chứng cần thu |
| --- | --- | --- |
| Chọn clip đã trim, đổi playhead khi đang quét | Mọi mốc nằm trong đoạn đã chụp. Frame timeline bằng frame nguồn quy đổi theo fps dự án, trừ `from`, cộng `start`. Tốc độ preview không đổi kết quả. | `brand-video-trim`, MEDIA-01, CHAT-02 |
| Người dùng bỏ ảnh có thông tin riêng và chọn **Allow once** | Bản ghi gửi mô phỏng khớp đúng các byte ảnh duyệt và nội dung hiển thị. Không có mẫu bị loại, đường dẫn hay lịch sử cũ. | `brand-video-consent`, BRAND-03/05, EMO-07 |
| Không có vision, từ chối gửi, đổi model hoặc thu hồi quyền trước khi gửi | Không gửi ảnh, không chạy ngầm qua tài khoản khác. Cho phép lấy màu cục bộ. | `brand-video-access`, CHAT-01/02, EMO-04 |
| Agent trả ID ngoài gói, ảnh có câu lệnh, JSON sai, box vượt ảnh hoặc có tài sản giả | Chặn kết quả không hợp lệ trước khi ghi. Không chọn lại ảnh bị loại, không tự mở lượt sửa. | `brand-video-invalid`, BRAND-03/05/06 |
| Đang duyệt thì thay file, đổi project hoặc nhận kết quả muộn của phiên cũ | Không ghi nhầm nguồn hoặc đề xuất. Hướng dẫn chọn lại đúng đoạn. | `brand-video-stale`, CHAT-02, BRAND-03 |
| Dừng trước khi gửi, mất mạng sau khi gửi, thoát app hoặc hết Trial | Không gửi lặp. Phục hồi đúng tài khoản, kết thúc giữ tín dụng và hiển thị chi phí. Không sinh nháp. | `brand-video-recovery`, CHAT-05, EMO-03/05/06 |
| Bấm lưu hai lần, lỗi đĩa, mở lại app, xóa video gốc, chia sẻ kit | Một nháp hợp lệ hoặc chưa ghi gì. Thử lưu lại không gọi AI. Kit đã lưu dùng được độc lập, gói không mang ảnh tham chiếu. | `brand-video-save`, BRAND-01/04/05 |
| Áp kiểu giá vào hai lớp chữ ở project khác, có thêm track khóa | Chỉ lớp đã duyệt đổi. Xem trước đúng kết quả export, vị trí mặc định giữ nguyên. Một Undo phục hồi project, kit vẫn tồn tại. | `brand-video-reuse`, BRAND-01/02/06, TL-01/03, VIDEO-01 |
| Người dùng bàn phím mở 12 ảnh, đến mục cuối ở 860 × 560 | Cuộn, xem bằng chứng, bỏ chọn, quay lại, hủy và lưu được. Không mất focus hoặc che nút. | Rune `brand-video-small`, CHAT-06, UI-01 |

Chạy dự án tạm với `EMOTION_STUDIO_LIBRARY` và `RUNE_PREFS_DIR` riêng. Kiểm tra `cargo xtask verify --plan` rồi `cargo xtask verify`, bổ sung kiểm tra render, Rune và Worker mô phỏng cho phần kế hoạch tự động chưa bao phủ. Trước phát hành cần review độc lập phần quyền, dữ liệu gửi, giới hạn phí và khôi phục.

### Các lựa chọn đề xuất cần chốt trước khi phát hành

| Quyết định | Khuyến nghị cho bản đầu | Khi nào mở rộng |
| --- | --- | --- |
| Đầu vào | Một video hoặc một đoạn nguồn tối đa 5 phút. Trọng tâm là file đã xuất. | Nhiều video cùng kênh khi cần phân biệt dấu hiệu lặp giữa nhiều tập. Thêm bản dựng gồm các lớp khi có duyệt nguồn riêng. |
| Đầu ra | Tạo kit mới sau duyệt. Cho sửa trước khi ghi. | Thêm chế độ bổ sung kit cũ sau khi có so sánh từng trường và xử lý xung đột. |
| Hình ảnh và tài sản | Chỉ gửi ảnh đã duyệt. Vị trí logo và mô tả font là tham khảo khi chưa có file gốc. | Ghép với kho logo và font do người dùng cung cấp, có bước xác nhận đúng tài sản. |
| Agent | Đo Emotion có vision trước. Cùng skill và cùng chuẩn đầu ra cho các agent đủ khả năng. | Bật từng adapter sau khi kiểm tra được giới hạn ảnh, quyền, chi phí và chất lượng. |

**Phạm vi kiểm chứng.** Xem [thử nghiệm Phase 1](#3-skill-và-cách-thử) và [đặc tả Brand kits](brand-kits.md). Các ngưỡng phát hành cần kiểm chứng trên video thực, với model, thời gian và chi phí thực tế.
