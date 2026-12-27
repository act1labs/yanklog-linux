const TRANSLATIONS: &[(&str, &str)] = &[
    (" · Pinned", " · Đã ghim"),
    ("1 hour", "1 giờ"),
    ("15 minutes", "15 phút"),
    ("1–{MAX_QUICK_PICK_ITEMS} clips. With enough recent clips, pins take up to half of unfiltered history.", "1–{MAX_QUICK_PICK_ITEMS} mục. Khi có đủ mục gần đây, các mục đã ghim chiếm tối đa một nửa danh sách chưa lọc."),
    ("A new version of yanklog is ready to install.", "Đã có phiên bản mới của yanklog để cài đặt."),
    ("About", "Giới thiệu"),
    ("Active", "Đang dùng"),
    ("Active profile", "Hồ sơ đang dùng"),
    ("Add a profile", "Thêm hồ sơ"),
    ("Add the Quick Pick command to your desktop keyboard shortcuts, then copy something to try yanklog.", "Gán phím tắt hệ thống cho lệnh Chọn nhanh, rồi sao chép nội dung bất kỳ để dùng thử yanklog."),
    ("All", "Tất cả"),
    ("All history", "Toàn bộ lịch sử"),
    ("Another profile already has this name.", "Đã có hồ sơ khác dùng tên này."),
    ("Appearance", "Hiển thị"),
    ("Back", "Quay lại"),
    ("Backup password", "Mật khẩu bản sao lưu"),
    ("Backup passwords must contain at least 8 characters.", "Mật khẩu sao lưu phải có ít nhất 8 ký tự."),
    ("Bind this command in your desktop keyboard settings. Shortcut registration is handled by the desktop environment, so GNOME, KDE, Xfce and others expose it in different places.", "Gán phím tắt cho lệnh này trong phần cài đặt bàn phím. Vị trí thiết lập phím tắt tùy thuộc vào môi trường máy tính như GNOME, KDE hoặc Xfce."),
    ("Blue", "Xanh dương"),
    ("Book", "Sách"),
    ("Calculator", "Máy tính bỏ túi"),
    ("Calendar", "Lịch"),
    ("Camera", "Máy ảnh"),
    ("Cancel", "Hủy"),
    ("Changes on every tab save automatically.", "Thay đổi trên mọi thẻ được lưu tự động."),
    ("Characters kept for each row.", "Số ký tự hiển thị trên mỗi hàng."),
    ("Characters.", "Số ký tự."),
    ("Characters. 0 means no limit.", "Số ký tự. Nhập 0 để bỏ giới hạn."),
    ("Check for update", "Kiểm tra bản cập nhật"),
    ("Checking for update...", "Đang kiểm tra bản cập nhật…"),
    ("Choose your protections", "Chọn cách bảo vệ dữ liệu"),
    ("Clear all {total}", "Xóa cả {total} mục"),
    ("Clear all…", "Xóa tất cả…"),
    ("Clear clipboard history?", "Xóa lịch sử bảng nhớ tạm?"),
    ("Clear {unpinned} unpinned", "Xóa {unpinned} mục chưa ghim"),
    ("Cleared {deleted} unpinned items", "Đã xóa {deleted} mục chưa ghim"),
    ("Clipboard history cleared", "Đã xóa lịch sử bảng nhớ tạm"),
    ("Clipboard history is already empty", "Lịch sử bảng nhớ tạm đã trống"),
    ("Clipboard history is stored locally. Backups use password-based XChaCha20-Poly1305 encryption.", "Lịch sử bảng nhớ tạm được lưu trên thiết bị. Bản sao lưu được mã hóa bằng XChaCha20-Poly1305 với mật khẩu."),
    ("Clipboard history is unavailable", "Không thể truy cập lịch sử bảng nhớ tạm"),
    ("Close", "Đóng"),
    ("Color", "Màu"),
    ("Command", "Lệnh"),
    ("Confirm password", "Xác nhận mật khẩu"),
    ("Continue", "Tiếp tục"),
    ("Copied to clipboard", "Đã sao chép vào bảng nhớ tạm"),
    ("Copy", "Sao chép"),
    ("Copy Command", "Sao chép lệnh"),
    ("Copy Path", "Sao chép đường dẫn"),
    ("Copy Quick Pick Command", "Sao chép lệnh Chọn nhanh"),
    ("Could not create startup directory: {err}", "Không thể tạo thư mục khởi động cùng hệ thống: {err}"),
    ("Could not delete entry", "Không thể xóa mục"),
    ("Could not derive the backup encryption key.", "Không thể tạo khóa mã hóa bản sao lưu từ mật khẩu."),
    ("Could not encrypt the backup.", "Không thể mã hóa bản sao lưu."),
    ("Could not export backup: {error}", "Không thể xuất bản sao lưu: {error}"),
    ("Could not open the profile “{name}”, so yanklog switched to the default one: {error}", "Không thể mở hồ sơ “{name}” nên yanklog đã chuyển sang hồ sơ mặc định: {error}"),
    ("Could not read history: {error}", "Không thể đọc lịch sử: {error}"),
    ("Could not read or save the profile list: {error}", "Không thể đọc hoặc lưu danh sách hồ sơ: {error}"),
    ("Could not read the existing database key: {error}", "Không thể đọc khóa cơ sở dữ liệu hiện có: {error}"),
    ("Could not remove startup entry: {err}", "Không thể xóa mục khởi động cùng hệ thống: {err}"),
    ("Could not request startup permission: {error}", "Không thể yêu cầu quyền khởi động cùng hệ thống: {error}"),
    ("Could not resolve app path", "Không tìm được đường dẫn đến ứng dụng"),
    ("Could not resolve config directory", "Không tìm được thư mục cấu hình"),
    ("Could not restore backup: {error}", "Không thể khôi phục bản sao lưu: {error}"),
    ("Could not restore entry", "Không thể khôi phục mục"),
    ("Could not restore every backup item", "Không thể khôi phục đầy đủ các mục trong bản sao lưu"),
    ("Could not save settings: {error}", "Không thể lưu cài đặt: {error}"),
    ("Could not switch profile: {error}", "Không thể chuyển hồ sơ: {error}"),
    ("Could not write startup entry: {err}", "Không thể ghi mục khởi động cùng hệ thống: {err}"),
    ("Create", "Tạo"),
    ("Dark", "Tối"),
    ("Database", "Cơ sở dữ liệu"),
    ("Database key", "Khóa cơ sở dữ liệu"),
    ("Database path copied", "Đã sao chép đường dẫn cơ sở dữ liệu"),
    ("Days to keep unpinned items. 0 keeps them forever.", "Số ngày lưu mục chưa ghim. Nhập 0 để lưu vô thời hạn."),
    ("Default", "Mặc định"),
    ("Delete", "Xóa"),
    ("Delete profile", "Xóa hồ sơ"),
    ("Delete this profile?", "Xóa hồ sơ này?"),
    ("Delete…", "Xóa…"),
    ("Design", "Thiết kế"),
    ("Distribution", "Bản phân phối"),
    ("Document", "Tài liệu"),
    ("Done", "Xong"),
    ("Each profile keeps its own encrypted history and recording rules. Only the active profile records what you copy.", "Mỗi hồ sơ có lịch sử được mã hóa và quy tắc ghi riêng. Chỉ hồ sơ đang dùng mới ghi nội dung bạn sao chép."),
    ("Earlier", "Trước đó"),
    ("Edit profile", "Sửa hồ sơ"),
    ("Edit…", "Sửa…"),
    ("Encrypt backup", "Mã hóa bản sao lưu"),
    ("Encrypted backup", "Bản sao lưu đã mã hóa"),
    ("Encrypted history", "Lịch sử đã mã hóa"),
    ("Encrypted on this device", "Được mã hóa trên thiết bị này"),
    ("Enter Copy   Ctrl+1–9 Copy directly   Ctrl+P Pin   Ctrl+Delete Remove   Tab All / Pinned   Esc Close", "Enter Sao chép   Ctrl+1–9 Sao chép trực tiếp   Ctrl+P Ghim   Ctrl+Delete Xóa   Tab Tất cả / Đã ghim   Esc Đóng"),
    ("Enter a profile name.", "Hãy nhập tên hồ sơ."),
    ("Entry deleted", "Đã xóa mục"),
    ("Entry pinned", "Đã ghim mục"),
    ("Entry restored", "Đã khôi phục mục"),
    ("Entry unpinned", "Đã bỏ ghim mục"),
    ("Existing matching items are updated; other history remains untouched. Pinned state and timestamps are preserved.", "Các mục trùng khớp sẽ được cập nhật. Những mục khác được giữ nguyên. Trạng thái ghim và thời điểm sao chép được giữ lại."),
    ("Export", "Xuất"),
    ("Export Backup", "Xuất bản sao lưu"),
    ("Export Encrypted Backup", "Xuất bản sao lưu đã mã hóa"),
    ("Export encrypted yanklog backup", "Xuất bản sao lưu yanklog đã mã hóa"),
    ("Exported {count} encrypted items", "Đã xuất {count} mục được mã hóa"),
    ("Failed to open yanklog database: {err}", "Không thể mở cơ sở dữ liệu yanklog: {err}"),
    ("Failed to relaunch yanklog: {err}", "Không thể khởi động lại yanklog: {err}"),
    ("Finish", "Hoàn tất"),
    ("Food", "Ăn uống"),
    ("Games", "Trò chơi"),
    ("General", "Chung"),
    ("Green", "Xanh lá"),
    ("Heart", "Trái tim"),
    ("History", "Lịch sử"),
    ("History limit", "Giới hạn lịch sử"),
    ("Home", "Nhà"),
    ("Icon", "Biểu tượng"),
    ("If a shortcut works in Terminal but not from the desktop, use the full path above. Desktop shortcuts often run with a smaller PATH than your shell.", "Nếu lệnh chạy trong thiết bị đầu cuối nhưng phím tắt không hoạt động, hãy dùng đường dẫn đầy đủ ở trên. Phím tắt hệ thống thường có ít thư mục hơn trong biến PATH."),
    ("Ignore one-time codes", "Bỏ qua mã dùng một lần"),
    ("Ignore secret-like values", "Bỏ qua dữ liệu có vẻ nhạy cảm"),
    ("Ignored words", "Từ cần bỏ qua"),
    ("Image", "Ảnh"),
    ("Image · {width}×{height}", "Ảnh · {width}×{height}"),
    ("Include settings", "Sao lưu cả cài đặt"),
    ("Indefinitely", "Vô thời hạn"),
    ("Install the new version from your software center, or run this command:\n\n{command}", "Cài đặt phiên bản mới từ trung tâm phần mềm hoặc chạy lệnh sau:\n\n{command}"),
    ("Install update", "Cài đặt bản cập nhật"),
    ("Installing the update...", "Đang cài đặt bản cập nhật…"),
    ("Installing the update... {percent}%", "Đang cài đặt bản cập nhật… {percent}%"),
    ("Installing yanklog {install_version}...", "Đang cài đặt yanklog {install_version}…"),
    ("It starts with an empty history.", "Hồ sơ mới chưa có lịch sử."),
    ("Items restored, but settings failed: {error}", "Đã khôi phục các mục nhưng không thể lưu cài đặt: {error}"),
    ("Just now", "Vừa xong"),
    ("Keep history", "Thời gian lưu lịch sử"),
    ("Keyboard shortcut", "Phím tắt"),
    ("Language", "Ngôn ngữ"),
    ("License", "Giấy phép"),
    ("Light", "Sáng"),
    ("Links", "Liên kết"),
    ("Linux Secret Service", "Secret Service trên Linux"),
    ("Linux direct install / AppImage", "Cài đặt trực tiếp trên Linux / AppImage"),
    ("Lock", "Ổ khóa"),
    ("Main menu", "Trình đơn chính"),
    ("Manage profiles…", "Quản lý hồ sơ…"),
    ("Maximum length", "Độ dài tối đa"),
    ("Minimum length", "Độ dài tối thiểu"),
    ("Monitoring", "Đang ghi"),
    ("Monitoring paused", "Đã tạm dừng ghi"),
    ("Monitoring resumed", "Đã tiếp tục ghi"),
    ("Music", "Âm nhạc"),
    ("Never record", "Không bao giờ ghi"),
    ("New profile", "Hồ sơ mới"),
    ("New profile…", "Hồ sơ mới…"),
    ("Next", "Tiếp"),
    ("No clipboard history yet", "Chưa có lịch sử bảng nhớ tạm"),
    ("No color", "Không màu"),
    ("No matching clipboard items", "Không tìm thấy mục phù hợp"),
    ("No matching clips", "Không tìm thấy mục phù hợp"),
    ("No pinned clips", "Chưa có mục đã ghim"),
    ("OK", "Đồng ý"),
    ("Older unpinned items are removed first.", "Các mục chưa ghim cũ nhất sẽ bị xóa trước."),
    ("One-time codes", "Mã dùng một lần"),
    ("Opacity", "Độ mờ đục"),
    ("Opening database location", "Đang mở thư mục chứa cơ sở dữ liệu"),
    ("Orange", "Cam"),
    ("Password (at least 8 characters)", "Mật khẩu (ít nhất 8 ký tự)"),
    ("Passwords do not match", "Mật khẩu không khớp"),
    ("Passwords, API keys and private tokens.", "Mật khẩu, khóa API và mã truy cập riêng tư."),
    ("Pause Monitoring", "Tạm dừng ghi"),
    ("Pause for 1 hour", "Tạm dừng ghi trong 1 giờ"),
    ("Pause for 15 minutes", "Tạm dừng ghi trong 15 phút"),
    ("Pause indefinitely", "Tạm dừng ghi vô thời hạn"),
    ("Pause until tomorrow", "Tạm dừng ghi đến ngày mai"),
    ("Paused", "Đã tạm dừng ghi"),
    ("Paused · {minutes} min left", "Đã tạm dừng ghi · Còn {minutes} phút"),
    ("People", "Nhóm người"),
    ("Person", "Người"),
    ("Pin", "Ghim"),
    ("Pink", "Hồng"),
    ("Pinned", "Đã ghim"),
    ("Pinned only", "Chỉ mục đã ghim"),
    ("Portable backup", "Sao lưu để chuyển dữ liệu"),
    ("Preferences > LXQt settings > Shortcut Keys > Add. Set the command above and choose the shortcut.", "Vào Tùy chọn > Cài đặt LXQt > Phím tắt > Thêm. Dùng lệnh ở trên và chọn phím tắt."),
    ("Preview", "Xem trước"),
    ("Preview length", "Độ dài bản xem trước"),
    ("Previous", "Trước"),
    ("Privacy", "Riêng tư"),
    ("Private clipboard history", "Lịch sử bảng nhớ tạm riêng tư"),
    ("Profile", "Hồ sơ"),
    ("Profile created", "Đã tạo hồ sơ"),
    ("Profile deleted", "Đã xóa hồ sơ"),
    ("Profile name", "Tên hồ sơ"),
    ("Profile names can have at most {count} characters.", "Tên hồ sơ có tối đa {count} ký tự."),
    ("Profile updated", "Đã cập nhật hồ sơ"),
    ("Profile: {name}", "Hồ sơ: {name}"),
    ("Profiles", "Hồ sơ"),
    ("Protect your backup", "Bảo vệ bản sao lưu"),
    ("Protected local file (Secret Service unavailable)", "Tệp cục bộ được bảo vệ (không thể truy cập Secret Service)"),
    ("Purple", "Tím"),
    ("Quick Pick", "Chọn nhanh"),
    ("Quick Pick command copied", "Đã sao chép lệnh Chọn nhanh"),
    ("Quick picker shortcut", "Phím tắt Chọn nhanh"),
    ("Quick picker shortcut setup", "Thiết lập phím tắt Chọn nhanh"),
    ("Quit", "Thoát"),
    ("Quit and reopen yanklog to use the new version.", "Thoát và mở lại yanklog để dùng phiên bản mới."),
    ("Quit yanklog", "Thoát yanklog"),
    ("Ready for faster copying", "Sẵn sàng sao chép nhanh hơn"),
    ("Recording rules", "Quy tắc ghi"),
    ("Red", "Đỏ"),
    ("Release notes are not available for this version.", "Không có ghi chú phát hành cho phiên bản này."),
    ("Report a problem", "Báo lỗi"),
    ("Restart yanklog to apply the language change.", "Khởi động lại yanklog để áp dụng ngôn ngữ mới."),
    ("Restore", "Khôi phục"),
    ("Restore Backup", "Khôi phục bản sao lưu"),
    ("Restore backup", "Khôi phục bản sao lưu"),
    ("Restore encrypted backup", "Khôi phục bản sao lưu đã mã hóa"),
    ("Restore encrypted yanklog backup", "Khôi phục bản sao lưu yanklog đã mã hóa"),
    ("Restore included settings", "Khôi phục cả cài đặt trong bản sao lưu"),
    ("Restored {count} encrypted items", "Đã khôi phục {count} mục được mã hóa"),
    ("Resume Monitoring", "Tiếp tục ghi"),
    ("Reveal in Files", "Hiện trong trình quản lý tệp"),
    ("Same as the active profile", "Giống hồ sơ đang dùng"),
    ("Save", "Lưu"),
    ("Save clipboard images up to 10 MiB as PNG.", "Lưu ảnh từ bảng nhớ tạm dưới dạng PNG, tối đa 10 MiB."),
    ("Save images", "Lưu ảnh"),
    ("Saved automatically", "Đã lưu tự động"),
    ("Saves and restores only the profile “{name}”.", "Chỉ sao lưu và khôi phục hồ sơ “{name}”."),
    ("Search clipboard history", "Tìm kiếm trong lịch sử bảng nhớ tạm"),
    ("Secret-like values", "Dữ liệu có vẻ nhạy cảm"),
    ("Secure key storage is unavailable ({error}). Unlock your keyring and start yanklog again.", "Không thể truy cập kho khóa an toàn ({error}). Hãy mở khóa chùm khóa rồi khởi động lại yanklog."),
    ("Sensitive-looking values can be filtered before they ever reach your history.", "Bạn có thể lọc dữ liệu có vẻ nhạy cảm trước khi lưu vào lịch sử."),
    ("Separate words with commas. Anything you copy that contains one of them is skipped.", "Phân cách các từ bằng dấu phẩy. Nội dung sao chép chứa một trong các từ này sẽ bị bỏ qua."),
    ("Settings", "Cài đặt"),
    ("Settings > Keyboard > Application Shortcuts > Add. Enter the command above, then press the shortcut.", "Vào Cài đặt > Bàn phím > Phím tắt ứng dụng > Thêm. Nhập lệnh ở trên rồi nhấn tổ hợp phím đã chọn."),
    ("Settings > Keyboard > View and Customize Shortcuts > Custom Shortcuts > Add. Use the command above and choose your preferred shortcut.", "Vào Cài đặt > Bàn phím > Xem và tùy chỉnh phím tắt > Phím tắt tùy chỉnh > Thêm. Dùng lệnh ở trên và chọn phím tắt."),
    ("Short numeric verification codes.", "Mã xác minh ngắn gồm các chữ số."),
    ("Shortcut command copied", "Đã sao chép lệnh dùng cho phím tắt"),
    ("Shortcut setup", "Thiết lập phím tắt"),
    ("Show yanklog", "Hiện yanklog"),
    ("Skip this version", "Bỏ qua phiên bản này"),
    ("Software Update", "Cập nhật phần mềm"),
    ("Source code", "Mã nguồn"),
    ("Standard settings", "Cài đặt tiêu chuẩn"),
    ("Star", "Ngôi sao"),
    ("Start at login was not enabled by the desktop portal.", "Cổng hệ thống chưa bật tính năng khởi động cùng hệ thống."),
    ("Start hidden and wait for the keyring, as at login", "Khởi động ẩn và chờ mở khóa chùm khóa, như khi đăng nhập"),
    ("Start without showing the main window", "Khởi động mà không hiện cửa sổ chính"),
    ("Start yanklog at login to monitor your clipboard.", "Khởi động yanklog cùng hệ thống để ghi lại nội dung bảng nhớ tạm."),
    ("Start yanklog when I sign in", "Khởi động yanklog cùng hệ thống"),
    ("Start {name} at login", "Khởi động {name} cùng hệ thống"),
    ("Starts quietly in the tray when you sign in.", "Khi bạn đăng nhập, ứng dụng chạy ẩn và hiện biểu tượng khay."),
    ("Startup", "Khởi động"),
    ("Startup permission request failed: {error}", "Yêu cầu quyền khởi động cùng hệ thống thất bại: {error}"),
    ("Startup permission request stopped unexpectedly.", "Yêu cầu quyền khởi động cùng hệ thống đã dừng đột ngột."),
    ("Startup registration is managed outside the Flatpak sandbox.", "Tính năng khởi động cùng hệ thống được quản lý bên ngoài môi trường Flatpak."),
    ("Storage", "Lưu trữ"),
    ("Switch to another profile to delete this one.", "Hãy chuyển sang hồ sơ khác để xóa hồ sơ này."),
    ("Switched to {name}", "Đã chuyển sang {name}"),
    ("System", "Theo hệ thống"),
    ("System Settings > Keyboard > Shortcuts > Add Command. Enter the command above, then assign the shortcut.", "Vào Cài đặt hệ thống > Bàn phím > Phím tắt > Thêm lệnh. Nhập lệnh ở trên rồi gán phím tắt."),
    ("System Settings > Keyboard > Shortcuts > Custom Shortcuts > Add custom shortcut. Enter the command above and assign a binding.", "Vào Cài đặt hệ thống > Bàn phím > Phím tắt > Phím tắt tùy chỉnh > Thêm phím tắt tùy chỉnh. Nhập lệnh ở trên rồi gán phím tắt."),
    ("Teal", "Xanh mòng két"),
    ("Terminal", "Dòng lệnh"),
    ("Text rules", "Quy tắc lọc văn bản"),
    ("The backup data is invalid.", "Dữ liệu sao lưu không hợp lệ."),
    ("The backup image data is invalid.", "Dữ liệu ảnh trong bản sao lưu không hợp lệ."),
    ("The database worker stopped unexpectedly.", "Tiến trình xử lý cơ sở dữ liệu đã dừng đột ngột."),
    ("The existing database key is invalid.", "Khóa cơ sở dữ liệu hiện có không hợp lệ."),
    ("The password is incorrect or the backup is damaged.", "Mật khẩu không đúng hoặc bản sao lưu bị hỏng."),
    ("The profile no longer exists.", "Hồ sơ không còn tồn tại."),
    ("The stored database key is invalid.", "Khóa cơ sở dữ liệu đã lưu không hợp lệ."),
    ("Theme", "Giao diện"),
    ("There are no items in this backup scope", "Không có mục nào để sao lưu trong phạm vi đã chọn"),
    ("These settings apply only to the profile “{name}”.", "Các cài đặt này chỉ áp dụng cho hồ sơ “{name}”."),
    ("This affects {total} saved item. You can keep pinned items, but clearing cannot be undone.", "Thao tác này ảnh hưởng đến {total} mục đã lưu. Bạn có thể giữ lại các mục đã ghim. Không thể hoàn tác việc xóa."),
    ("This affects {total} saved items. You can keep pinned items, but clearing cannot be undone.", "Thao tác này ảnh hưởng đến {total} mục đã lưu. Bạn có thể giữ lại các mục đã ghim. Không thể hoàn tác việc xóa."),
    ("This backup was created by an unsupported yanklog version.", "Bản sao lưu này được tạo bằng phiên bản yanklog không được hỗ trợ."),
    ("This is not a supported yanklog backup.", "yanklog không hỗ trợ bản sao lưu này."),
    ("Timed pause options", "Tùy chọn thời gian tạm dừng"),
    ("Today", "Hôm nay"),
    ("Travel", "Du lịch"),
    ("Undo", "Hoàn tác"),
    ("Unpin", "Bỏ ghim"),
    ("Until tomorrow", "Đến ngày mai"),
    ("Update available", "Có bản cập nhật"),
    ("Update available: yanklog {version}", "Có bản cập nhật yanklog {version}"),
    ("Update check failed.", "Không thể kiểm tra bản cập nhật."),
    ("Update check failed:\n\n{err}", "Không thể kiểm tra bản cập nhật:\n\n{err}"),
    ("Update failed.", "Không thể cập nhật."),
    ("Update failed:\n\n{err}", "Không thể cập nhật:\n\n{err}"),
    ("Update installed", "Đã cài đặt bản cập nhật"),
    ("Update installed, but restart failed:\n\n{err}", "Đã cài đặt bản cập nhật nhưng không thể khởi động lại:\n\n{err}"),
    ("Updates are disabled for yanklog dev builds.", "Tính năng cập nhật bị tắt trong bản phát triển của yanklog."),
    ("Updates are managed by Flatpak.", "Flatpak quản lý việc cập nhật."),
    ("Updates are managed by Snap.", "Snap quản lý việc cập nhật."),
    ("Version", "Phiên bản"),
    ("Visible items", "Số mục hiển thị"),
    ("Web", "Web"),
    ("Website", "Trang web"),
    ("Welcome to yanklog", "Chào mừng bạn đến với yanklog"),
    ("What to save, for how long and what to ignore. You can change them later in Settings.", "Lưu nội dung gì, trong bao lâu và bỏ qua những gì. Bạn có thể thay đổi sau trong Cài đặt."),
    ("Window", "Cửa sổ"),
    ("Yellow", "Vàng"),
    ("Yesterday", "Hôm qua"),
    ("bank, private, scratch", "ngân hàng, riêng tư, nháp"),
    ("the database is unavailable", "không thể truy cập cơ sở dữ liệu"),
    ("yanklog backups", "Bản sao lưu yanklog"),
    ("yanklog database key", "Khóa cơ sở dữ liệu yanklog"),
    ("yanklog exposes the quick picker as a command. Bind this exact command in your Linux desktop keyboard settings:", "Gán phím tắt cho lệnh Chọn nhanh dưới đây trong phần cài đặt bàn phím của môi trường Linux:"),
    ("yanklog is already up to date ({APP_VERSION}).", "yanklog đang ở phiên bản mới nhất ({APP_VERSION})."),
    ("yanklog keeps clipboard content on this device and does not transmit your history.", "yanklog lưu nội dung bảng nhớ tạm trên thiết bị này và không gửi lịch sử đi đâu."),
    ("yanklog keeps your clipboard history encrypted on this computer. Your clipboard content is not transmitted anywhere.", "yanklog mã hóa lịch sử bảng nhớ tạm trên máy này. Nội dung bảng nhớ tạm không được gửi đi đâu."),
    ("yanklog · monitoring paused", "yanklog · Đã tạm dừng ghi"),
    ("{count} character", "{count} ký tự"),
    ("{count} characters", "{count} ký tự"),
    ("{count} days ago", "{count} ngày trước"),
    ("{count} hours ago", "{count} giờ trước"),
    ("{count} item", "{count} mục"),
    ("{count} items", "{count} mục"),
    ("{count} line", "{count} dòng"),
    ("{count} lines", "{count} dòng"),
    ("{count} mins ago", "{count} phút trước"),
    ("{first}–{last} of {total}", "{first}–{last} trong tổng số {total} mục"),
    ("“{name}” and its whole history, pinned items included, will be deleted. This cannot be undone.", "“{name}” và toàn bộ lịch sử, kể cả các mục đã ghim, sẽ bị xóa. Không thể hoàn tác thao tác này."),
];

use std::fmt::Display;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    En,
    Vi,
}

static LANGUAGE: OnceLock<Language> = OnceLock::new();

/// Like gettext, `LANGUAGE` is a priority list: its first English or Vietnamese entry
/// wins. Otherwise the first non-empty locale decides, even if it is neither.
pub fn resolve_language(
    setting: &str,
    language: &str,
    lc_all: &str,
    lc_messages: &str,
    lang: &str,
) -> Language {
    match setting {
        "en" => return Language::En,
        "vi" => return Language::Vi,
        _ => {}
    }
    let supported = |locale: &str| {
        if locale.starts_with("vi") {
            Some(Language::Vi)
        } else if locale.starts_with("en") {
            Some(Language::En)
        } else {
            None
        }
    };
    if let Some(language) = language.split(':').find_map(supported) {
        return language;
    }
    [lc_all, lc_messages, lang]
        .into_iter()
        .find(|locale| !locale.is_empty())
        .and_then(supported)
        .unwrap_or(Language::En)
}

pub fn init(setting: &str) {
    LANGUAGE.get_or_init(|| {
        let locale = |name| std::env::var(name).unwrap_or_default();
        resolve_language(
            setting,
            &locale("LANGUAGE"),
            &locale("LC_ALL"),
            &locale("LC_MESSAGES"),
            &locale("LANG"),
        )
    });
}

fn language() -> Language {
    LANGUAGE.get().copied().unwrap_or(Language::En)
}

fn translation(english: &str) -> Option<&'static str> {
    (language() == Language::Vi)
        .then(|| TRANSLATIONS.iter().find(|(key, _)| *key == english))
        .flatten()
        .map(|(_, vietnamese)| *vietnamese)
}

#[cfg(test)]
pub fn has_translation(english: &str) -> bool {
    TRANSLATIONS.iter().any(|(key, _)| *key == english)
}

pub fn tr(english: &'static str) -> &'static str {
    translation(english).unwrap_or(english)
}

pub fn trf(english: &'static str, values: &[(&str, &dyn Display)]) -> String {
    interpolate(tr(english), values)
}

fn interpolate(template: &str, values: &[(&str, &dyn Display)]) -> String {
    use std::fmt::Write;

    let mut result = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, token)) = rest.split_once('{') {
        result.push_str(before);
        let Some((name, after)) = token.split_once('}') else {
            result.push('{');
            result.push_str(token);
            return result;
        };
        if let Some((_, value)) = values.iter().find(|(key, _)| *key == name) {
            let _ = write!(result, "{value}");
        } else {
            result.push('{');
            result.push_str(name);
            result.push('}');
        }
        rest = after;
    }
    result.push_str(rest);
    result
}

/// Core backup errors are strings. Translate known messages and preserve opaque diagnostics.
pub fn backup_error(error: &str, fallback: &'static str) -> String {
    match translation(error) {
        Some(message) => message.to_string(),
        None if language() == Language::Vi => trf(fallback, &[("error", &error)]),
        None => error.to_string(),
    }
}

pub fn format_timestamp(timestamp: &str) -> String {
    if language() == Language::En {
        return yanklog_core::format_timestamp(timestamp);
    }
    let Ok(date) = timestamp.parse::<chrono::DateTime<chrono::Utc>>() else {
        return timestamp.to_string();
    };
    let local = date.with_timezone(&chrono::Local);
    let elapsed = chrono::Local::now() - local;
    if elapsed.num_seconds() < 60 {
        tr("Just now").to_string()
    } else if elapsed.num_minutes() < 60 {
        trf("{count} mins ago", &[("count", &elapsed.num_minutes())])
    } else if elapsed.num_hours() < 24 {
        trf("{count} hours ago", &[("count", &elapsed.num_hours())])
    } else if elapsed.num_days() < 7 {
        trf("{count} days ago", &[("count", &elapsed.num_days())])
    } else {
        local.format("%d/%m/%Y").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn resolves_language_in_precedence_order() {
        use Language::{En, Vi};
        for (setting, language, lc_all, lc_messages, lang, expected) in [
            ("en", "vi", "vi", "vi", "vi", En),
            ("vi", "en", "en", "en", "en", Vi),
            ("system", "vi_VN:en_US", "en", "en", "en", Vi),
            ("system", "fr:vi", "en", "en", "en", Vi),
            ("system", "fr", "vi", "en", "en", Vi),
            ("system", "", "vi_VN.UTF-8", "en", "en", Vi),
            ("system", "", "C", "vi", "vi", En),
            ("system", "", "", "vi", "en", Vi),
            ("system", "", "", "en", "vi", En),
            ("system", "", "", "", "vi-VN", Vi),
            ("system", "", "", "", "", En),
            ("invalid", "", "", "", "vi", Vi),
        ] {
            assert_eq!(
                resolve_language(setting, language, lc_all, lc_messages, lang),
                expected
            );
        }
    }

    #[test]
    fn translations_have_unique_keys_and_nonempty_values() {
        let mut keys = HashSet::new();
        for &(english, vietnamese) in TRANSLATIONS {
            assert!(keys.insert(english), "duplicate key: {english}");
            assert!(!vietnamese.trim().is_empty(), "empty value: {english}");
            let placeholders = |template: &'static str| {
                template
                    .split('{')
                    .skip(1)
                    .filter_map(|token| token.split_once('}').map(|(name, _)| name))
                    .collect::<HashSet<_>>()
            };
            assert_eq!(placeholders(english), placeholders(vietnamese), "{english}");
        }
    }

    #[test]
    fn interpolation_supports_reordering_and_keeps_values_literal() {
        assert_eq!(
            interpolate("{last}–{first}", &[("first", &"{last}"), ("last", &4)]),
            "4–{last}"
        );
    }
}
