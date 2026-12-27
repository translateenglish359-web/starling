from flask import Flask
app = Flask(__name__)

@app.route("/")
def home():
    return """
    <body style="background:#0F0F1A; color:white; text-align:center; font-family:Arial; padding-top:100px;">
        <h1 style="color:#A78BFA; font-size:50px;">REX LAUNCHER</h1>
        <p>Ini UI pertamamu yang kamu bikin sendiri!</p>
        <button style="background:#A78BFA; color:white; border:none; padding:20px 60px; font-size:20px; border-radius:20px;">PLAY RUSH</button>
    </body>
    """

app.run(host="0.0.0.0", port=5000)
