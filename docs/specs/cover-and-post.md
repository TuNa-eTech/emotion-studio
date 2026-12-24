# Cover và nội dung đăng

Người dùng làm ảnh cover, title và description cho video ngay trong panel xem trước, qua ba tab **Video · Cover · Post**. Cover và nội dung đăng thuộc về từng project.

**Trạng thái** — Xong bước 1 (dữ liệu), bước 2 (ba tab, trang Post), bước 3 (tab Cover), bước 4 (lưu cover ra file) và bước 5 (skill cho agent). Chưa chạy trên macOS, xem phần Review.

- Mức rủi ro L4 vì đổi định dạng `project.json`. Quy tắc liên quan: TL-01, TL-03, PRJ-01, PUB-01 đến PUB-09.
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

### Tab Cover

Stage nhận một tài liệu dẫn xuất, `Project::cover_scene()`: clip của video bị khóa ở dưới, mỗi lớp của cover là một clip đứng yên ở trên. Nhờ vậy preview, kéo thả, bắt dính, sửa chữ, đổi màu và lưu ra file dùng chung mã với video. Đã bỏ cách vẽ cover bằng đường riêng vì hình có thể lệch với bản xuất.

- Thanh dưới stage chọn khung hình của cover. Kéo là một bước hoàn tác, bấm từng khung liền nhau cũng là một bước.
- Playhead của timeline đứng yên khi làm cover. **Use playhead** lấy khung ở playhead làm cover.
- Tua trên timeline hoặc bấm phát thì quay lại tab Video.
- Chưa có cover thì hiện khung ở playhead. Thay đổi đầu tiên tạo cover.
- Thêm được chữ, hình chữ nhật, quầng sáng và ảnh. Ảnh kéo thả từ Media hoặc Finder vào stage cũng được. Video và âm thanh bị từ chối kèm thông báo.
- Chọn lớp trên cover thì bỏ chọn clip trên timeline, nên phím Delete chỉ có một nghĩa.
- Media ghi "On cover" cho file chỉ dùng trong cover, và nút xác nhận xóa ghi số lớp mất theo.

### Lưu cover ra file

Nút lưu ở thanh dưới stage mở hộp thoại của hệ điều hành, có hai định dạng JPEG và PNG. Nút chỉ hiện khi đã có cover.

- JPEG đứng đầu vì nhẹ hơn PNG nhiều với hình quay thật, mà các nền tảng đều giới hạn dung lượng. Với YouTube, các nguồn bên thứ ba ghi khác nhau, 2 MB hoặc 50 MB, chưa xác nhận được trên trang chính thức. App không kiểm tra dung lượng.
- Ảnh to bằng khung hình của project, ví dụ 1920 × 1080, và lấy từ file gốc chứ không từ bản nhẹ.
- Vẽ xong mới thay file cũ. Tên thiếu đuôi thì thêm `.jpg`, và khi đó không ghi đè file có sẵn vì chưa ai được hỏi.
- Cover được chụp lại lúc bấm nút, nên sửa tiếp trong khi lưu không ảnh hưởng.
- Thiếu file media đang hiện trên cover thì từ chối và nêu tên file.
- Ảnh đại diện của project trong danh sách dùng cover. Project có cover từ trước đổi ảnh ở lần lưu kế tiếp.

### Nhờ agent

Skill [social-post](../../crates/library/project-template/.agents/skills/social-post/SKILL.md) hướng dẫn xem video trước, chọn khung hình, đặt chữ, viết title và description, không bịa thông tin. Skill nằm trong mọi project như `fframes-video`.

- `studio cover` vẽ cover hiện tại để agent tự xem lại. `studio check` báo số ký tự đã dùng của từng nền tảng, vì agent đếm chữ hay sai.
- Ability **Cover** và **Post** nằm trong nhóm Publish của menu `#`. Nút trò chuyện ở tab Cover và tab Post gắn sẵn ability đó và đặt con trỏ vào ô chat. Người dùng tự gửi.
- Agent chỉ sửa `cover` và `post`. Phương án khác thì ghi trong chat. Cả lượt là một bước hoàn tác.
- Agent không đăng bài được.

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
| Tab Cover đang mở | Thêm chữ, gõ, bấm Enter rồi Delete | Lớp mất, clip của video còn nguyên | Rune `cover-delete` |
| Chưa có cover, playhead ở khung 40 | Bấm sang ba khung rồi hoàn tác một lần | Không còn cover | `steps_in_a_row_are_undone_at_once` |
| Đích đã có file cùng tên | Vẽ cover bị lỗi | File cũ còn nguyên, không sót file tạm | `a_cover_replaces_a_file_only_once_it_is_drawn` |
| Đã có cover | Bấm lưu và chọn chỗ | Có file JPEG và thông báo tên file | Rune `cover-save` |
| Project chưa có cover | Agent chạy `studio cover` | Báo chưa có cover và cách tạo | `an_agent_can_look_at_the_cover_and_sees_how_long_the_post_is` |
| Tab Post đang mở | Bấm nút hỏi agent | Ability có trong tin nhắn, chưa gửi gì | Rune `post-ask` |
| Tab Cover đang mở | Chọn công cụ Comment | Video hiện lại | Rune `video-tab` |
| Project phiên bản 1–4 | Mở, sao chép hoặc nhập | Mở được, chưa có cover. Bản sao giữ cover và nội dung đăng | `older_documents_open_without_a_cover_and_copies_keep_theirs` |

## Tương thích và khôi phục

`VERSION` lên 5, vì app cũ bỏ mất hai trường mới khi lưu. App cũ báo project mới hơn và không mở. Project phiên bản 1–4 được nâng khi lưu lần sau. Cách ghi file an toàn không đổi.

## Review

Bước 1: test chạy trên Linux.

Bước 2: trang Post, hàng tab và test của `crates/app/src/post.rs` đã chạy trên Linux trong một khung thử tạm, phần còn lại của app là giả lập. Đã xem ảnh chụp ở các cỡ panel từ 200 đến 700 điểm. Toàn bộ app chỉ được kiểm tra kiểu và Clippy cho macOS.

Bước 3: `canvas`, `stage`, `cover` và các lệnh của chúng đã chạy trên Linux trong khung thử, engine Metal và phần còn lại của app là giả lập. Đã chạy hơn 30 tình huống thêm, kéo, đổi cỡ, xóa, tua, hoàn tác, đổi tab, khóa khi agent làm, và xem ảnh chụp ở panel rộng 200 đến 700 điểm. Kéo thả file vào cover chưa chạy trong khung thử.

Bước 4: việc ghi file, thay file và mã hóa JPEG, PNG đã chạy trên Linux, cả qua nút lưu trong khung thử. Hình do engine Metal vẽ thì chưa.

Bước 5: lệnh `studio`, ability và cách tìm ability đã chạy trên Linux với phần vẽ giả lập. Hai nút hỏi agent chỉ được thử là bấm được và gọi đúng ability. Chưa cho agent thật dùng skill, nên chất lượng cover và bài viết chưa được đánh giá.

Chưa chạy vì cần macOS: test của `crates/app` và `crates/render`, golden render, các kịch bản Rune, gồm cả `post`, `post-undo`, `cover-tab`, `cover`, `cover-delete`, `cover-save`, `post-ask`, `video-tab`. Ảnh chuẩn `chat.png` còn ghi 8 ability, cần xem lại khi chạy. Chưa có review độc lập.
