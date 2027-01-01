# Font linh hoạt và kiểu chữ

Người dùng và agent dùng được mọi font cho mọi chữ trong video: tự tìm, tự tải, tự áp dụng, không phải đi tìm file. Clip chữ có đủ kiểu chữ thường gặp nên không phải viết Scene chỉ để có viền hay xuống dòng.

**Trạng thái** — Xong cả sáu bước: vẽ đúng mọi font, font trong Scene, nguồn font và lệnh cho agent, bảng chọn font, kiểu chữ, font Brand Kit.

- Mức rủi ro L4 vì đổi định dạng `project.json` (8 → 9) và mẫu video (1 → 2). Quy tắc liên quan: TL-03, PRJ-01, SCENE-01, TPL-01, MEDIA-04, FONT-01 đến FONT-04, BRAND-07.
- Giữ nguyên: dự án cũ vẽ như trước, vùng cách ly và quyền của agent, skill `fframes-video` giống hệt bản gốc.

## Quyết định đã duyệt

| Câu hỏi | Chọn |
| --- | --- |
| Clip chữ làm được tới đâu? | Font và kiểu chữ đầy đủ. Chấp nhận bản app cũ không mở được dự án mới. |
| Lấy font từ đâu? | Google Fonts, font cài trên máy, và file TTF, OTF, TTC, OTC, WOFF, WOFF2. |
| Agent tải font có phải hỏi không? | Không, vì miễn phí. Chat ghi rõ font nào đã thêm. |
| Agent có được đổi font Brand Kit không? | Có, khi người dùng yêu cầu. Chat báo rõ và Undo được. |

## Cách font được vẽ

- Mỗi file font trong dự án có thêm một tên riêng `font-<16 ký tự đầu của mã SHA-256>`, chỉ trong bộ nhớ. Clip chữ gọi tên riêng, nên hai file trùng họ, trùng độ đậm vẫn cùng vẽ được.
- Scene gọi tên họ thật (`font-family="Playfair Display"`) hoặc `scene.font("title_font")`. Dòng `//! title_font: font` ở đầu cảnh tạo ô chọn font trong phần cài đặt.
- Tên họ không tồn tại thì vẽ bằng Inter, không để chữ biến mất.
- Chữ mà font không có được tìm trong các font khác của dự án trước khi hiện ô vuông.
- Thiếu file font: xem trước vẽ tạm bằng Inter, xuất video dừng và báo lỗi.

## Nguồn font

- Danh mục Google Fonts nằm sẵn trong app, tìm được khi không có mạng. Làm mới bằng `cargo xtask fonts`.
- App chỉ gọi `fonts.googleapis.com` và `fonts.gstatic.com`, không cần khóa, không theo chuyển hướng, có giới hạn dung lượng và thời gian chờ. Yêu cầu chỉ chứa tên font, không chứa nội dung video.
- Font đã tải nằm trong `<thư viện>/.fonts` để dự án khác dùng lại, và được chép vào `assets` của dự án đang mở.
- Bản quyền font cài trên máy thuộc về nơi phát hành. Nhiều font, kể cả của Apple, không cho chia sẻ lại file.

## Lệnh cho agent

Agent dòng lệnh dùng `studio fonts`, Emotion có công cụ `fonts` tương đương. App tải thay agent nên agent không cần mạng.

| Lệnh | Làm gì |
| --- | --- |
| `studio fonts` | Font của dự án, chữ nào dùng font nào, chữ cái còn thiếu |
| `studio fonts search WORDS` | Tìm theo tên, nhóm, ngôn ngữ. `mac:` tìm trên máy, `brand:` tìm trong Brand Kit đã ghim |
| `studio fonts add "FAMILY:400,700i"` | Đưa font vào dự án và trả mã để dùng ngay |
| `studio fonts release CLIP_ID` | Cho chữ rời font Brand Kit trong lượt này |

`studio check` báo thêm font thiếu file, chữ cái còn thiếu và tên font lạ trong Scene.

### Font Brand Kit

Chữ dùng font Brand Kit không trỏ tới file nào trong Media, nên app nhận ra và giữ font đó. Agent muốn đổi thì phải gọi `release` với đúng clip hoặc lớp cover. Lệnh chỉ có tác dụng trong lượt đang chạy, không dùng được cho track bị khóa, và cả lượt vẫn là một bước Undo. Chat liệt kê chữ đã rời font Brand.

Thêm font từ Brand Kit tạo ra một font thường trong Media. Font Brand mà chữ trong dự án đang dùng thì không thêm lại, vì làm vậy sẽ mất phần bảo vệ ở trên; agent được trả mã để dùng thẳng.

## Kiểu chữ

`Text.style` là tùy chọn và chỉ ghi trường nào khác mặc định. Định dạng cho agent nằm trong [project-format.md](../../crates/library/project-template/project-format.md), dữ liệu trong [text.rs](../../crates/project/src/text.rs).

- `x` là tâm khung và `y` là chân dòng đầu, như trước, nên kéo thả và dự án cũ không đổi.
- Khoảng cách, viền và bóng tính theo cỡ chữ, nên phóng to giữ nguyên tỉ lệ.
- Chỗ xuống dòng được tính một lần khi dựng hình, bằng bộ đo của chính trình vẽ. Xem trước và bản xuất dùng chung kết quả.

## Kiểm chứng

| Given | When | Observable outcome | Test or evidence |
| --- | --- | --- | --- |
| Hai file trùng tên họ | Vẽ hai clip | Mỗi clip đúng font của nó | `two_files_with_the_same_names_are_drawn_side_by_side` |
| TTC, WOFF, WOFF2 | Import | Mỗi mặt chữ thành một font | `collections_and_web_fonts_become_single_fonts`, `a_web_font_is_unpacked_and_found_again` |
| File font bị mất | Xem trước, rồi xuất | Xem trước bằng Inter, xuất báo lỗi | `text_stays_in_the_picture_without_its_font_but_is_not_exported` |
| Scene dùng font của dự án | Xóa font | Scene về Inter, clip còn nguyên | `a_scene_writes_in_the_fonts_of_the_project`, `a_scene_stays_when_its_font_is_removed` |
| Tải lỗi, quá lớn hoặc bị dừng | Thêm font | Không để lại file dở | `a_font_is_downloaded_once_and_never_by_halves` |
| Agent thêm font giữa lượt | Undo lượt | Chữ về font cũ, font còn trong Media | `an_agent_adds_a_font_in_its_turn` |
| Chữ dùng font Brand | Agent đổi font | Từ chối, chỉ ra lệnh `release` | `an_agent_leaves_a_brand_font_only_by_name_and_for_one_turn`, `text_leaves_its_brand_font_once_it_is_released` |
| Chữ nhiều dòng có viền và bóng | Xem trước, rồi xuất | Hình giống nhau | `the_export_has_the_text_of_the_preview` |
| Dự án phiên bản 8 | Mở | Chữ vẫn trên một dòng như trước | `lines_of_older_projects_stay_on_one_line` |
| Cửa sổ 860 × 560, chỉ bàn phím | Chọn font, chỉnh kiểu chữ | Làm được trọn vẹn | Rune `font-list-small`, `font-offline-small`, `font-text-small`, `font-style-small` |

## Recovery and compatibility

- Dự án phiên bản 8 được nâng khi mở: ký tự xuống dòng trong chữ thành dấu cách, đúng như bản cũ đã vẽ. App cũ từ chối mở dự án phiên bản 9.
- Font được ghi trọn vẹn rồi mới đổi tên vào chỗ. Tài liệu chỉ đổi sau khi mọi font của lệnh đã có đủ.
- Undo một lượt của agent trả chữ về font cũ. Font đã tải là một bước riêng "Add fonts" và vẫn nằm trong Media.
- Không có khoản phí nào.

## Review

- Kiểm tra tự động không gọi mạng. Câu trả lời của Google lấy từ file mẫu qua `EMOTION_TEST_FONTS`.
- Case `font-style-small` tìm ra các ô màu của bảng Typography không nhận bàn phím. Đã sửa, và ô màu trên thanh công cụ cũng nhận bàn phím theo.
- Google đổi địa chỉ hoặc cách trả file thì việc tải dừng với lỗi rõ ràng. Font đã có vẫn dùng được, và vẫn import tay được.
