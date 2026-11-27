use std::path::Path;

/// 휴지통으로 옮기지 못했을 때의 오류.
#[derive(Debug, thiserror::Error)]
#[error("휴지통으로 옮기지 못했습니다. 파일의 권한을 확인하세요: {0}")]
pub struct TrashError(#[from] trash::Error);

/// 파일을 휴지통으로 옮긴다. 영구 삭제하지 않는다.
#[cfg(target_os = "macos")]
pub fn move_to_trash(path: &Path) -> Result<(), TrashError> {
    use trash::macos::{DeleteMethod, TrashContextExtMacos};

    let mut context = trash::TrashContext::default();
    // Finder를 조종하는 방식은 별도의 자동화 권한을 요구하므로 OS의 파일 기능을 쓴다.
    context.set_delete_method(DeleteMethod::NsFileManager);
    Ok(context.delete(path)?)
}

/// 파일을 휴지통으로 옮긴다. 영구 삭제하지 않는다.
#[cfg(not(target_os = "macos"))]
pub fn move_to_trash(path: &Path) -> Result<(), TrashError> {
    Ok(trash::delete(path)?)
}
