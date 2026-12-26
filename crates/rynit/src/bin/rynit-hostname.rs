fn main() -> std::io::Result<()> {
    let name = std::fs::read_to_string("/etc/hostname")?;
    let name = name.trim();
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
    {
        return Err(std::io::Error::other("invalid /etc/hostname"));
    }
    rustix::system::sethostname(name.as_bytes())?;
    Ok(())
}
