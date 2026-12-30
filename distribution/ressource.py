"""The icon and the version card of the Windows program: python ressource.py folder version > app.rc
The folder holds 16.png, 32.png, 48.png and 256.png; icone.ico is written there."""
import pathlib, struct, sys

folder, version = pathlib.Path(sys.argv[1]), sys.argv[2]
sizes = [16, 32, 48, 256]
images = [(folder / f"{s}.png").read_bytes() for s in sizes]
at, head = 6 + 16 * len(sizes), struct.pack("<HHH", 0, 1, len(sizes))
for s, i in zip(sizes, images):
    head += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(i), at)
    at += len(i)
(folder / "icone.ico").write_bytes(head + b"".join(images))
numbers = ",".join((version.split(".") + ["0"] * 4)[:4])
print(f"""1 ICON "icone.ico"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040C04B0"
    BEGIN
      VALUE "FileDescription", "OMFS Planner"
      VALUE "ProductName", "OMFS Planner"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "LegalCopyright", "GPL 3"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x40C, 1200
  END
END""")
