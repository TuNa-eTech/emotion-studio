# Cover và nội dung đăng

Người dùng làm ảnh cover, title và description cho video ngay trong panel xem trước, qua ba tab **Video · Cover · Post**. Cover và nội dung đăng thuộc về từng project.

**Trạng thái** — Xong bước 1 (dữ liệu) và bước 2 (ba tab, trang Post). Tab Cover mới là chỗ trống, chưa vẽ được cover và agent chưa có skill riêng.

- Mức rủi ro L4 vì đổi định dạng `project.json`. Quy tắc liên quan: TL-01, TL-03, PRJ-01, PUB-01 đến PUB-04.
- Giữ nguyên: timeline, tên project, cách dựng và xuất video.

## Quyết định đã duyệt

| Câu hỏi | Chọn |
| --- | --- |
| Title và description theo từng nền tảng? | Dùng chung một bộ. Giao diện đếm ký tự theo nền tảng, tài liệu không giới hạn độ dài. |
| Tạo ảnh cover bằng AI? | Chưa làm. Cover ghép từ khung hình của video và các lớp. |
| Sửa video thì cover có đổi theo? | Có. Cover chỉ lưu số khung hình, không lưu bản chụp. |
| Agent có được hướng dẫn riêng? | Có, một skill `social-post` cho cả cover và nội dung đăng. |

## Dữ liệu

`Project` có thêm `cover` và `post`, xem [publishing.rs](../../crates/project/src/publishing.rs). Định dạng cho agent nằm trong [project-format.md](../../crates/library/project-template/project-format.md).

- Lớp của cover đứng yên nên chỉ nhận `Text`, `Rect`, `Glow` và `Image`.
- Đổi tỷ lệ khung hình thì các lớp giữ khoảng cách tới tâm, giống clip.
- Xóa file media thì các lớp dùng file đó mất theo, trong cùng một bước hoàn tác.
- Video ngắn lại thì giữ số khung hình đã chọn. Khi vẽ, khung quá cuối video nghĩa là khung cuối.

## Giao diện

Ba tab nằm trong hàng công cụ của panel xem trước nên không tốn thêm chiều cao. Panel hẹp thì tab còn biểu tượng, hẹp nữa thì còn một nút mở menu. Toàn màn hình chỉ có video.

- Rời tab Video thì video dừng. Phát video, chọn công cụ góp ý hoặc mở toàn màn hình thì quay lại tab Video. Mở project khác cũng về tab Video.
- Bản góp ý đang viết dở được hỏi giữ hay bỏ trước khi đổi tab.
- Chữ vào tài liệu theo từng phím và lưu như mọi chỉnh sửa. Gõ liền trong một ô là một bước hoàn tác. Rời ô, đổi ô hoặc có thay đổi khác xen vào thì bắt đầu bước mới.
- Khi agent đang làm, hai ô chỉ đọc và vẫn copy được.

### Giới hạn độ dài

Chỉ đếm và báo vượt, không cắt chữ. Đếm theo đơn vị UTF-16 của phần sẽ được dán, không tính khoảng trắng hai đầu.

| Nền tảng | Giới hạn | Nguồn |
| --- | --- | --- |
| YouTube title | 100 ký tự | [YouTube Help](https://support.google.com/youtube/answer/57407?hl=en) |
| YouTube description | 5.000 ký tự | [YouTube Help](https://support.google.com/youtube/answer/12948449?hl=en-GB) |
| TikTok, title và description gộp | 2.200 đơn vị UTF-16 | [TikTok for Developers](https://developers.tiktok.com/doc/content-posting-api-reference-direct-post) |
| Instagram, title và description gộp | 2.200 ký tự | Chỉ có nguồn bên thứ ba, chưa xác nhận được trong tài liệu của Meta |

[YouTube Data API](https://developers.google.com/youtube/v3/docs/videos) ghi description tối đa 5.000 **byte**. Tiếng Việt có dấu tốn 2–3 byte một chữ nên giới hạn này chặt hơn nhiều. Khi app tự đăng qua API thì phải đếm byte.

## Tiêu chí chấp nhận

| Khi có | Và | Thì | Bằng chứng |
| --- | --- | --- | --- |
| Project bất kỳ | Đặt cover và nội dung đăng rồi hoàn tác | Project trở lại như cũ, clip và tên project không đổi | `a_cover_and_a_post_are_set_undone_and_leave_the_video_alone` |
| Lớp trùng id, thiếu file, sai font hoặc là âm thanh | Đặt cover hoặc mở file | Từ chối cả cover, tài liệu không đổi | `a_cover_that_cannot_be_drawn_is_refused_whole` |
| Agent ghi sai màu, cỡ, khung hình hoặc title nhiều dòng | Soát tài liệu | Báo đúng lớp bị sai | `a_cover_and_a_post_may_be_written_and_mistakes_name_their_layer` |
| Con trỏ ở ô title | Gõ, sang ô description gõ tiếp, rồi hoàn tác hai lần | Lần đầu mất description, lần sau mất title | `each_field_and_each_visit_is_a_step`, Rune `post-undo` |
| Mọi clip đang được chọn | Bấm ⌘D và ⌘G khi con trỏ ở ô description | Timeline không đổi | Rune `post` |
| Đang gõ dở title | Có thay đổi khác xen vào rồi gõ tiếp | Hoàn tác từng bước, không mất thay đổi xen giữa | `another_edit_while_typing_keeps_its_own_step` |
| Tab Cover đang mở | Chọn công cụ Comment | Video hiện lại | Rune `video-tab` |
| Project phiên bản 1–4 | Mở, sao chép hoặc nhập | Mở được, chưa có cover. Bản sao giữ cover và nội dung đăng | `older_documents_open_without_a_cover_and_copies_keep_theirs` |

## Tương thích và khôi phục

`VERSION` lên 5, vì app cũ bỏ mất hai trường mới khi lưu. App cũ báo project mới hơn và không mở. Project phiên bản 1–4 được nâng khi lưu lần sau. Cách ghi file an toàn không đổi.

## Các bước tiếp theo

3. Tab Cover: chọn khung hình, chỉnh lớp trên ảnh. Mục Media phải tính cả file chỉ dùng trong cover khi hiện số lần dùng và khi hỏi trước lúc xóa, hiện `uses()` chỉ đếm clip.
4. Xuất cover PNG và JPG, ảnh thu nhỏ của project dùng cover.
5. Skill `social-post`, ability `#Cover` và `#Post`, lệnh `studio cover`.

## Review

Bước 1: test chạy trên Linux.

Bước 2: trang Post, hàng tab và test của `crates/app/src/post.rs` đã chạy trên Linux trong một khung thử tạm, phần còn lại của app là giả lập. Đã xem ảnh chụp ở các cỡ panel từ 200 đến 700 điểm. Toàn bộ app chỉ được kiểm tra kiểu và Clippy cho macOS.

Chưa chạy vì cần macOS: test của `crates/app` và `crates/render`, golden render, các kịch bản Rune, gồm cả bốn kịch bản mới `post`, `post-undo`, `cover-tab`, `video-tab`. Chưa có review độc lập.
